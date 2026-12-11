use crate::models::BoxingMatch;
use crate::settings::{write_private_file, DropboxSettings};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use thiserror::Error;
use uuid::Uuid;

pub const DROPBOX_AUTHORIZE_URL: &str = "https://www.dropbox.com/oauth2/authorize";
pub const DROPBOX_TOKEN_URL: &str = "https://api.dropboxapi.com/oauth2/token";
pub const DROPBOX_DOWNLOAD_URL: &str = "https://content.dropboxapi.com/2/files/download";
pub const DROPBOX_UPLOAD_URL: &str = "https://content.dropboxapi.com/2/files/upload";

#[derive(Debug, Error)]
pub enum DropboxError {
    #[error("Dropbox sync is not configured")]
    NotConfigured,
    #[error("Network error contacting Dropbox: {0}")]
    Network(String),
    #[error("Dropbox authentication expired or invalid: {0}")]
    Unauthorized(String),
    #[error("Dropbox API error ({status}): {message}")]
    Api { status: u16, message: String },
    #[error("Invalid JSON from Dropbox: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// Abstract HTTP transport for the Dropbox v2 API so all OAuth2 and file operations can be tested deterministically.
pub trait DropboxTransport: Send + Sync {
    fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<HttpResponse, DropboxError>;
}

/// RAII temporary file with `0600` permissions on Unix that is always deleted on drop.
#[derive(Debug)]
pub struct TempFileGuard {
    path: PathBuf,
}

impl TempFileGuard {
    pub fn create_private(prefix: &str, ext: &str, data: &[u8]) -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(format!("{}-{}.{}", prefix, Uuid::new_v4(), ext));
        write_private_file(&path, data)?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Formats HTTP headers for a `curl -K <config>` file so secret tokens never appear in process `argv`.
pub fn build_curl_config(headers: &[(&str, &str)]) -> String {
    let mut out = String::new();
    for (k, v) in headers {
        let clean_k = k.replace(['\r', '\n'], "");
        let clean_v = v.replace(['\r', '\n'], "");
        let escaped = format!("{}: {}", clean_k, clean_v)
            .replace('\\', "\\\\")
            .replace('"', "\\\"");
        out.push_str(&format!("header = \"{}\"\n", escaped));
    }
    out
}

/// Builds `curl` CLI arguments referencing the private `-K` header config and optional `--data-binary @file` payload.
pub fn build_curl_args(config_path: &Path, body_path: Option<&Path>, url: &str) -> Vec<String> {
    let data_arg = match body_path {
        Some(p) => format!("@{}", p.display()),
        None => String::new(),
    };
    vec![
        "-sS".to_string(),
        "--max-time".to_string(),
        "15".to_string(),
        "-X".to_string(),
        "POST".to_string(),
        "-K".to_string(),
        config_path.display().to_string(),
        "--data-binary".to_string(),
        data_arg,
        "-w".to_string(),
        "\n%{http_code}".to_string(),
        url.to_string(),
    ]
}

/// Default `curl`-backed HTTP transport (works across Linux, macOS, and Windows 10/11 without native TLS build dependencies).
#[derive(Debug, Clone, Default)]
pub struct CurlDropboxTransport;

impl DropboxTransport for CurlDropboxTransport {
    fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<HttpResponse, DropboxError> {
        let config_contents = build_curl_config(headers);
        let config_guard =
            TempFileGuard::create_private("boxing-curl-hdr", "cfg", config_contents.as_bytes())
                .map_err(|e| DropboxError::Network(format!("Failed to write curl config: {}", e)))?;

        let body_guard = if body.is_empty() {
            None
        } else {
            Some(
                TempFileGuard::create_private("boxing-curl-body", "tmp", body).map_err(|e| {
                    DropboxError::Network(format!("Failed to write request body: {}", e))
                })?,
            )
        };

        let args = build_curl_args(
            config_guard.path(),
            body_guard.as_ref().map(|g| g.path()),
            url,
        );

        let output = Command::new("curl")
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| DropboxError::Network(format!("Failed to launch curl: {}", e)))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(DropboxError::Network(if stderr.is_empty() {
                format!("curl exited with {}", output.status)
            } else {
                stderr
            }));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let (resp_body, status_str) = stdout.rsplit_once('\n').ok_or_else(|| {
            DropboxError::Network("Unexpected response format from curl".to_string())
        })?;
        let status: u16 = status_str.trim().parse().map_err(|_| {
            DropboxError::Network(format!("Invalid HTTP status code: {}", status_str.trim()))
        })?;

        Ok(HttpResponse {
            status,
            body: resp_body.to_string(),
        })
    }
}

/// PKCE (RFC 7636) verifier and S256 challenge pair for Dropbox OAuth2 authorization without a client secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkceSession {
    pub code_verifier: String,
    pub code_challenge: String,
}

impl PkceSession {
    /// Generates a new cryptographically random 64-character URL-safe PKCE verifier and S256 challenge.
    pub fn generate() -> Self {
        let raw = format!(
            "{}{}{}",
            Uuid::new_v4().simple(),
            Uuid::new_v4().simple(),
            Uuid::new_v4().simple()
        );
        Self::from_verifier(&raw[..64])
    }

    pub fn from_verifier(verifier: impl Into<String>) -> Self {
        let code_verifier = verifier.into();
        let digest = sha256(code_verifier.as_bytes());
        let code_challenge = base64url_encode(&digest);
        Self {
            code_verifier,
            code_challenge,
        }
    }

    /// Builds the browser URL where the user authorizes the app and receives an authorization code.
    pub fn authorize_url(&self, app_key: &str) -> String {
        format!(
            "{}?client_id={}&response_type=code&code_challenge={}&code_challenge_method=S256&token_access_type=offline",
            DROPBOX_AUTHORIZE_URL,
            url_encode(app_key.trim()),
            url_encode(&self.code_challenge)
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthTokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_in: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncOutcome {
    pub matches: Vec<BoxingMatch>,
    pub local_updated: bool,
    pub remote_updated: bool,
    pub token_refreshed: bool,
}

pub struct DropboxClient<T: DropboxTransport = CurlDropboxTransport> {
    transport: T,
}

impl Default for DropboxClient<CurlDropboxTransport> {
    fn default() -> Self {
        Self::new(CurlDropboxTransport)
    }
}

impl<T: DropboxTransport> DropboxClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    /// Exchanges an OAuth2 PKCE authorization code for a short-lived `access_token` and long-lived `refresh_token`.
    pub fn exchange_auth_code(
        &self,
        app_key: &str,
        auth_code: &str,
        code_verifier: &str,
    ) -> Result<OAuthTokenResponse, DropboxError> {
        let form = format!(
            "code={}&grant_type=authorization_code&client_id={}&code_verifier={}",
            url_encode(auth_code.trim()),
            url_encode(app_key.trim()),
            url_encode(code_verifier.trim()),
        );
        let resp = self.transport.post(
            DROPBOX_TOKEN_URL,
            &[("Content-Type", "application/x-www-form-urlencoded")],
            form.as_bytes(),
        )?;
        if resp.status != 200 {
            return Err(DropboxError::Api {
                status: resp.status,
                message: extract_dropbox_error(&resp.body),
            });
        }
        let token: OAuthTokenResponse = serde_json::from_str(&resp.body)?;
        Ok(token)
    }

    /// Exchanges a long-lived `refresh_token` for a fresh `access_token`.
    pub fn refresh_access_token(
        &self,
        app_key: &str,
        refresh_token: &str,
    ) -> Result<String, DropboxError> {
        let form = format!(
            "grant_type=refresh_token&refresh_token={}&client_id={}",
            url_encode(refresh_token.trim()),
            url_encode(app_key.trim()),
        );
        let resp = self.transport.post(
            DROPBOX_TOKEN_URL,
            &[("Content-Type", "application/x-www-form-urlencoded")],
            form.as_bytes(),
        )?;
        if resp.status != 200 {
            return Err(DropboxError::Unauthorized(extract_dropbox_error(
                &resp.body,
            )));
        }
        let token: OAuthTokenResponse = serde_json::from_str(&resp.body)?;
        Ok(token.access_token)
    }

    fn ensure_access_token(
        &self,
        settings: &mut DropboxSettings,
    ) -> Result<(String, bool), DropboxError> {
        if let Some(ref token) = settings.access_token {
            if !token.trim().is_empty() {
                return Ok((token.trim().to_string(), false));
            }
        }
        if let Some(ref refresh) = settings.refresh_token {
            if !refresh.trim().is_empty() && !settings.app_key.trim().is_empty() {
                let fresh = self.refresh_access_token(&settings.app_key, refresh)?;
                settings.access_token = Some(fresh.clone());
                return Ok((fresh, true));
            }
        }
        Err(DropboxError::NotConfigured)
    }

    /// Downloads the remote `matches.json` from Dropbox, returning `Ok(None)` if the file does not exist yet.
    /// Automatically refreshes the access token on 401 if a refresh token is configured.
    pub fn download_matches(
        &self,
        settings: &mut DropboxSettings,
    ) -> Result<(Option<Vec<BoxingMatch>>, bool), DropboxError> {
        let (mut token, mut refreshed) = self.ensure_access_token(settings)?;
        let remote_path = settings.normalized_remote_path();
        let api_arg = serde_json::json!({ "path": remote_path }).to_string();

        let mut resp = self.transport.post(
            DROPBOX_DOWNLOAD_URL,
            &[
                ("Authorization", &format!("Bearer {}", token)),
                ("Dropbox-API-Arg", &api_arg),
                ("Content-Type", "application/octet-stream"),
            ],
            b"",
        )?;

        if resp.status == 401 {
            if let Some(ref refresh) = settings.refresh_token.clone() {
                if !refresh.trim().is_empty() && !settings.app_key.trim().is_empty() {
                    token = self.refresh_access_token(&settings.app_key, refresh)?;
                    settings.access_token = Some(token.clone());
                    refreshed = true;
                    resp = self.transport.post(
                        DROPBOX_DOWNLOAD_URL,
                        &[
                            ("Authorization", &format!("Bearer {}", token)),
                            ("Dropbox-API-Arg", &api_arg),
                            ("Content-Type", "application/octet-stream"),
                        ],
                        b"",
                    )?;
                }
            }
        }

        match resp.status {
            200 => {
                if resp.body.trim().is_empty() {
                    Ok((Some(Vec::new()), refreshed))
                } else {
                    let matches: Vec<BoxingMatch> = serde_json::from_str(&resp.body)?;
                    Ok((Some(matches), refreshed))
                }
            }
            409 if resp.body.contains("not_found") => Ok((None, refreshed)),
            401 => Err(DropboxError::Unauthorized(extract_dropbox_error(
                &resp.body,
            ))),
            status => Err(DropboxError::Api {
                status,
                message: extract_dropbox_error(&resp.body),
            }),
        }
    }

    /// Uploads the given matches list to Dropbox, overwriting the remote `matches.json`.
    /// Automatically refreshes the access token on 401 if a refresh token is configured.
    pub fn upload_matches(
        &self,
        settings: &mut DropboxSettings,
        matches: &[BoxingMatch],
    ) -> Result<bool, DropboxError> {
        let (mut token, mut refreshed) = self.ensure_access_token(settings)?;
        let remote_path = settings.normalized_remote_path();
        let api_arg = serde_json::json!({
            "path": remote_path,
            "mode": "overwrite",
            "mute": true
        })
        .to_string();
        let payload = serde_json::to_string_pretty(matches)?;

        let mut resp = self.transport.post(
            DROPBOX_UPLOAD_URL,
            &[
                ("Authorization", &format!("Bearer {}", token)),
                ("Dropbox-API-Arg", &api_arg),
                ("Content-Type", "application/octet-stream"),
            ],
            payload.as_bytes(),
        )?;

        if resp.status == 401 {
            if let Some(ref refresh) = settings.refresh_token.clone() {
                if !refresh.trim().is_empty() && !settings.app_key.trim().is_empty() {
                    token = self.refresh_access_token(&settings.app_key, refresh)?;
                    settings.access_token = Some(token.clone());
                    refreshed = true;
                    resp = self.transport.post(
                        DROPBOX_UPLOAD_URL,
                        &[
                            ("Authorization", &format!("Bearer {}", token)),
                            ("Dropbox-API-Arg", &api_arg),
                            ("Content-Type", "application/octet-stream"),
                        ],
                        payload.as_bytes(),
                    )?;
                }
            }
        }

        match resp.status {
            200 => Ok(refreshed),
            401 => Err(DropboxError::Unauthorized(extract_dropbox_error(
                &resp.body,
            ))),
            status => Err(DropboxError::Api {
                status,
                message: extract_dropbox_error(&resp.body),
            }),
        }
    }

    /// Performs a full two-way merge sync between `local_matches` and Dropbox:
    /// 1. Downloads remote `matches.json` (if present).
    /// 2. Merges local and remote matches by match ID (excluding `settings.deleted_match_ids` and preferring more progressed match state).
    /// 3. Uploads the merged list back to Dropbox if remote was missing or differed from the merged state.
    pub fn sync_matches(
        &self,
        settings: &mut DropboxSettings,
        local_matches: &[BoxingMatch],
    ) -> Result<SyncOutcome, DropboxError> {
        let (remote_opt, mut token_refreshed) = self.download_matches(settings)?;
        let remote_slice = remote_opt.as_deref().unwrap_or(&[]);

        let merged = merge_matches(local_matches, remote_slice, &settings.deleted_match_ids);

        let mut local_sorted = local_matches.to_vec();
        local_sorted.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));

        let mut remote_sorted = remote_slice.to_vec();
        remote_sorted.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));

        let local_updated = merged != local_sorted;
        let needs_upload = remote_opt.is_none() || merged != remote_sorted;

        let mut remote_updated = false;
        if needs_upload {
            let refreshed_on_upload = self.upload_matches(settings, &merged)?;
            token_refreshed = token_refreshed || refreshed_on_upload;
            remote_updated = true;
        }

        Ok(SyncOutcome {
            matches: merged,
            local_updated,
            remote_updated,
            token_refreshed,
        })
    }
}

/// Computes a progression rank tuple for a match so that when the same match exists on two devices,
/// the more progressed version wins during conflict resolution.
fn match_progression_key(m: &BoxingMatch) -> (bool, usize, u8, bool, u8) {
    let is_complete = m.is_complete() || m.outcome.is_some();
    let locked_count = m.locked_rounds.len();
    let active_round_num = match &m.active_round {
        Some(r) => r.round_number,
        None => u8::MAX,
    };
    let has_walkout = m.walkout_score.is_some();
    let active_deductions = m
        .active_round
        .as_ref()
        .map(|r| 20u8.saturating_sub(r.fighter_a_score.saturating_add(r.fighter_b_score)))
        .unwrap_or(0);
    (
        is_complete,
        locked_count,
        active_round_num,
        has_walkout,
        active_deductions,
    )
}

/// Merges two versions of the same `BoxingMatch` (same UUID), preferring the higher `revision`
/// (so explicit edits, undos, and point restorations win over stale snapshots), falling back to
/// progression rank for equal/legacy revisions while preserving non-empty BoxRec IDs and walkout score.
pub fn resolve_match_conflict(local: &BoxingMatch, remote: &BoxingMatch) -> BoxingMatch {
    let (primary, secondary) = if local.revision != remote.revision {
        if remote.revision > local.revision {
            (remote, local)
        } else {
            (local, remote)
        }
    } else {
        let local_key = match_progression_key(local);
        let remote_key = match_progression_key(remote);
        // Prefer the more progressed version; if equal, prefer local
        if remote_key > local_key {
            (remote, local)
        } else {
            (local, remote)
        }
    };

    let mut resolved = primary.clone();
    if resolved.fighter_a_boxrec_id.is_none() {
        resolved.fighter_a_boxrec_id = secondary.fighter_a_boxrec_id.clone();
    }
    if resolved.fighter_b_boxrec_id.is_none() {
        resolved.fighter_b_boxrec_id = secondary.fighter_b_boxrec_id.clone();
    }
    if resolved.walkout_score.is_none() {
        resolved.walkout_score = secondary.walkout_score.clone();
    }
    resolved
}

/// Merges local and remote match lists by match UUID, excluding any deleted match IDs,
/// and sorts the result in reverse chronological order (most recent first).
pub fn merge_matches(
    local: &[BoxingMatch],
    remote: &[BoxingMatch],
    deleted_ids: &[Uuid],
) -> Vec<BoxingMatch> {
    let mut map: HashMap<Uuid, BoxingMatch> = HashMap::new();

    for m in remote {
        if !deleted_ids.contains(&m.id) {
            map.insert(m.id, m.clone());
        }
    }

    for m in local {
        if deleted_ids.contains(&m.id) {
            continue;
        }
        match map.get(&m.id) {
            Some(rem) => {
                let merged = resolve_match_conflict(m, rem);
                map.insert(m.id, merged);
            }
            None => {
                map.insert(m.id, m.clone());
            }
        }
    }

    let mut result: Vec<BoxingMatch> = map.into_values().collect();
    result.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));
    result
}

fn extract_dropbox_error(body: &str) -> String {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(body) {
        if let Some(desc) = val.get("error_description").and_then(|v| v.as_str()) {
            return desc.to_string();
        }
        if let Some(summary) = val.get("error_summary").and_then(|v| v.as_str()) {
            return summary.to_string();
        }
    }
    let trimmed = body.trim();
    if trimmed.is_empty() {
        "Unknown Dropbox error".to_string()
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

/// Base64url encoding without padding (RFC 4648 §5) as required by RFC 7636 PKCE S256.
pub fn base64url_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((data.len() * 4).div_ceil(3));
    let mut i = 0;
    while i + 3 <= data.len() {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8) | (data[i + 2] as u32);
        out.push(ALPHABET[((n >> 18) & 0x3F) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 0x3F) as usize] as char);
        out.push(ALPHABET[((n >> 6) & 0x3F) as usize] as char);
        out.push(ALPHABET[(n & 0x3F) as usize] as char);
        i += 3;
    }
    let rem = data.len() - i;
    if rem == 1 {
        let n = (data[i] as u32) << 16;
        out.push(ALPHABET[((n >> 18) & 0x3F) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 0x3F) as usize] as char);
    } else if rem == 2 {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8);
        out.push(ALPHABET[((n >> 18) & 0x3F) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 0x3F) as usize] as char);
        out.push(ALPHABET[((n >> 6) & 0x3F) as usize] as char);
    }
    out
}

/// Pure-Rust SHA-256 (FIPS 180-4) for PKCE S256 challenge generation.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0x00);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];

        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}
