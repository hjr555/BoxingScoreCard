use crate::dropbox::HttpResponse;
use crate::models::BoxingMatch;
use std::collections::{HashMap, HashSet};
use std::process::{Command, Stdio};
use thiserror::Error;

pub const WIKIDATA_API_URL: &str = "https://www.wikidata.org/w/api.php";
const USER_AGENT: &str = concat!(
    "BoxingScoreCard/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/hjr555/BoxingScoreCard)"
);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoxRecFighter {
    pub full_name: String,
    pub boxrec_id: String,
    pub description: Option<String>,
}

#[derive(Debug, Error)]
pub enum BoxRecSearchError {
    #[error("Enter a fighter name to search")]
    EmptyQuery,
    #[error("Network error searching BoxRec: {0}")]
    Network(String),
    #[error("Search API error ({status}): {message}")]
    Api { status: u16, message: String },
    #[error("Invalid JSON from search API: {0}")]
    Json(#[from] serde_json::Error),
}

/// Abstract HTTP GET transport so BoxRec/Wikidata fighter lookup tests run deterministically offline.
pub trait BoxRecSearchTransport: Send + Sync {
    fn get(&self, url: &str) -> Result<HttpResponse, BoxRecSearchError>;
}

/// Default `curl`-backed GET transport (zero native-TLS build dependencies across Linux, macOS, Windows).
#[derive(Debug, Clone, Default)]
pub struct CurlBoxRecSearchTransport;

impl BoxRecSearchTransport for CurlBoxRecSearchTransport {
    fn get(&self, url: &str) -> Result<HttpResponse, BoxRecSearchError> {
        let output = Command::new("curl")
            .args([
                "-sS",
                "--max-time",
                "8",
                "-H",
                &format!("User-Agent: {}", USER_AGENT),
                "-w",
                "\n%{http_code}",
                url,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| BoxRecSearchError::Network(format!("Failed to launch curl: {}", e)))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(BoxRecSearchError::Network(if stderr.is_empty() {
                format!("curl exited with {}", output.status)
            } else {
                stderr
            }));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let (resp_body, status_str) = stdout.rsplit_once('\n').ok_or_else(|| {
            BoxRecSearchError::Network("Unexpected response format from curl".to_string())
        })?;
        let status: u16 = status_str.trim().parse().map_err(|_| {
            BoxRecSearchError::Network(format!("Invalid HTTP status code: {}", status_str.trim()))
        })?;

        Ok(HttpResponse {
            status,
            body: resp_body.to_string(),
        })
    }
}

pub struct BoxRecSearchClient<T: BoxRecSearchTransport = CurlBoxRecSearchTransport> {
    transport: T,
}

impl Default for BoxRecSearchClient<CurlBoxRecSearchTransport> {
    fn default() -> Self {
        Self::new(CurlBoxRecSearchTransport)
    }
}

impl<T: BoxRecSearchTransport> BoxRecSearchClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    /// Searches Wikidata entities carrying BoxRec ID property `P1967` by fighter name,
    /// returning full fighter names, verified numeric BoxRec IDs, and short descriptions.
    pub fn search_fighters(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<BoxRecFighter>, BoxRecSearchError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Err(BoxRecSearchError::EmptyQuery);
        }
        let limit = limit.clamp(1, 20);

        let srsearch = format!("{} haswbstatement:P1967", trimmed);
        let search_url = format!(
            "{}?action=query&list=search&srsearch={}&srlimit={}&format=json",
            WIKIDATA_API_URL,
            url_encode(&srsearch),
            limit
        );
        let search_resp = self.transport.get(&search_url)?;
        if search_resp.status != 200 {
            return Err(BoxRecSearchError::Api {
                status: search_resp.status,
                message: truncate_error(&search_resp.body),
            });
        }

        let search_json: serde_json::Value = serde_json::from_str(&search_resp.body)?;
        let qids: Vec<String> = search_json
            .pointer("/query/search")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| item.get("title").and_then(|t| t.as_str()))
                    .map(|s| s.to_string())
                    .collect()
            })
            .unwrap_or_default();

        if qids.is_empty() {
            return Ok(Vec::new());
        }

        let entities_url = format!(
            "{}?action=wbgetentities&ids={}&props=labels|descriptions|claims&languages=en&format=json",
            WIKIDATA_API_URL,
            url_encode(&qids.join("|"))
        );
        let entities_resp = self.transport.get(&entities_url)?;
        if entities_resp.status != 200 {
            return Err(BoxRecSearchError::Api {
                status: entities_resp.status,
                message: truncate_error(&entities_resp.body),
            });
        }

        let entities_json: serde_json::Value = serde_json::from_str(&entities_resp.body)?;
        let Some(entities_obj) = entities_json.get("entities").and_then(|v| v.as_object()) else {
            return Ok(Vec::new());
        };

        let mut seen_ids: HashSet<String> = HashSet::new();
        let mut fighters = Vec::new();

        for qid in &qids {
            let Some(entity) = entities_obj.get(qid) else {
                continue;
            };
            let Some(boxrec_id) = extract_p1967(entity) else {
                continue;
            };
            let Some(full_name) = extract_label(entity) else {
                continue;
            };
            if !seen_ids.insert(boxrec_id.clone()) {
                continue;
            }
            let description = entity
                .pointer("/descriptions/en/value")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());

            fighters.push(BoxRecFighter {
                full_name,
                boxrec_id,
                description,
            });
            if fighters.len() >= limit {
                break;
            }
        }

        Ok(fighters)
    }
}

/// Instant offline fighter search across locally saved matches that already carry BoxRec IDs.
pub fn search_local_fighters(
    matches: &[BoxingMatch],
    query: &str,
    limit: usize,
) -> Vec<BoxRecFighter> {
    let trimmed = query.trim();
    if trimmed.is_empty() || limit == 0 {
        return Vec::new();
    }
    let q_lower = trimmed.to_lowercase();

    let mut by_id: HashMap<String, (u8, BoxRecFighter)> = HashMap::new();
    for m in matches {
        let pairs = [
            (&m.fighter_a, m.fighter_a_boxrec_id.as_deref()),
            (&m.fighter_b, m.fighter_b_boxrec_id.as_deref()),
        ];
        for (name, id_opt) in pairs {
            let Some(id_raw) = id_opt else {
                continue;
            };
            let id = id_raw.trim();
            if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let name_trimmed = name.trim();
            let name_lower = name_trimmed.to_lowercase();
            let rank = if name_lower == q_lower || id == trimmed {
                0
            } else if name_lower.starts_with(&q_lower) {
                1
            } else if name_lower
                .split_whitespace()
                .any(|part| part.starts_with(&q_lower))
            {
                2
            } else if name_lower.contains(&q_lower) || id.contains(trimmed) {
                3
            } else {
                continue;
            };

            let fighter = BoxRecFighter {
                full_name: name_trimmed.to_string(),
                boxrec_id: id.to_string(),
                description: Some("Saved match".to_string()),
            };
            by_id
                .entry(id.to_string())
                .and_modify(|(existing_rank, existing)| {
                    if rank < *existing_rank
                        || (rank == *existing_rank
                            && fighter.full_name.len() > existing.full_name.len())
                    {
                        *existing_rank = rank;
                        *existing = fighter.clone();
                    }
                })
                .or_insert((rank, fighter));
        }
    }

    let mut ranked: Vec<(u8, BoxRecFighter)> = by_id.into_values().collect();
    ranked.sort_by(|(ra, fa), (rb, fb)| {
        ra.cmp(rb)
            .then_with(|| fa.full_name.cmp(&fb.full_name))
            .then_with(|| fa.boxrec_id.cmp(&fb.boxrec_id))
    });
    ranked.into_iter().take(limit).map(|(_, f)| f).collect()
}

/// Merges local and remote BoxRec search results, deduplicating by BoxRec ID and preferring
/// remote results' richer descriptions while preserving any local-only matches.
pub fn merge_fighter_results(
    local: Vec<BoxRecFighter>,
    remote: Vec<BoxRecFighter>,
    limit: usize,
) -> Vec<BoxRecFighter> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();

    for f in remote.into_iter().chain(local.into_iter()) {
        if seen.insert(f.boxrec_id.clone()) {
            out.push(f);
            if out.len() >= limit {
                break;
            }
        }
    }
    out
}

fn extract_label(entity: &serde_json::Value) -> Option<String> {
    if let Some(en) = entity
        .pointer("/labels/en/value")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(en.to_string());
    }
    entity
        .get("labels")
        .and_then(|v| v.as_object())
        .and_then(|map| {
            map.values().find_map(|entry| {
                entry
                    .get("value")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
            })
        })
}

fn extract_p1967(entity: &serde_json::Value) -> Option<String> {
    entity
        .pointer("/claims/P1967")
        .and_then(|v| v.as_array())?
        .iter()
        .find_map(|claim| {
            let val = claim
                .pointer("/mainsnak/datavalue/value")
                .and_then(|v| v.as_str())?
                .trim();
            if !val.is_empty() && val.chars().all(|c| c.is_ascii_digit()) {
                Some(val.to_string())
            } else {
                None
            }
        })
}

fn truncate_error(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        "Unexpected error".to_string()
    } else {
        trimmed.chars().take(120).collect()
    }
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}
