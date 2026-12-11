pub mod boxrec;
pub mod dropbox;
pub mod models;
pub mod service;
pub mod settings;
pub mod storage;
pub mod timer;

pub use boxrec::{
    merge_fighter_results, search_local_fighters, BoxRecFighter, BoxRecSearchClient,
    BoxRecSearchError, BoxRecSearchTransport, CurlBoxRecSearchTransport,
};
pub use dropbox::{
    build_curl_args, build_curl_config, merge_matches, resolve_match_conflict,
    CurlDropboxTransport, DropboxClient, DropboxError, DropboxTransport, HttpResponse,
    OAuthTokenResponse, PkceSession, SyncOutcome, TempFileGuard,
};
pub use models::{
    fighter_last_name, ActiveRound, BoxingMatch, FighterSide, FinishMethod, MatchOutcome,
    RoundScore, DEFAULT_BREAK_DURATION_SECS, DEFAULT_INITIAL_POINTS, DEFAULT_ROUND_DURATION_SECS,
    DEFAULT_SCHEDULED_ROUNDS, WALKOUT_ROUND_NUMBER,
};
pub use service::ScoringService;
pub use settings::{
    AppSettings, DropboxSettings, JsonSettingsRepository, DEFAULT_DROPBOX_REMOTE_PATH,
};
pub use storage::{JsonMatchRepository, MatchRepository, StorageError};
pub use timer::{MatchTimer, TimerPhase, TimerPrompt};

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use std::time::Duration;

    #[test]
    fn test_title_format() {
        let date = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let m = BoxingMatch::new("Joshua", "Fury", date);
        assert_eq!(m.title(), "Joshua v Fury (01 Jan 2026)");
    }

    #[test]
    fn test_walkout_and_round_scoring() {
        let date = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let mut m = BoxingMatch::with_config("Joshua", "Fury", date, 3, 180, 60);

        // Starts at Pre-Fight Walkout (round_number 0), both at 10
        let active = m.active_round.as_ref().unwrap();
        assert!(active.is_walkout());
        assert_eq!(active.round_number, 0);
        assert_eq!(active.fighter_a_score, 10);
        assert_eq!(active.fighter_b_score, 10);

        // Score Walkout: Joshua 9 - 10 Fury
        assert!(m.deduct_point(FighterSide::FighterA));
        let locked_walkout = m.lock_round().unwrap();
        assert!(locked_walkout.is_walkout());
        assert_eq!(locked_walkout.fighter_a_score, 9);
        assert_eq!(locked_walkout.fighter_b_score, 10);
        assert!(m.walkout_score.is_some());

        // Official total excludes the fun walkout score
        assert_eq!(m.total_scores(), (0, 0));

        // Now in Round 1, both start at 10
        let active_r1 = m.active_round.as_ref().unwrap();
        assert_eq!(active_r1.round_number, 1);
        assert_eq!(active_r1.fighter_a_score, 10);
        assert_eq!(active_r1.fighter_b_score, 10);

        // Deduct point from Fury (10 -> 9 -> 8) and restore one (8 -> 9)
        assert!(m.deduct_point(FighterSide::FighterB));
        assert!(m.deduct_point(FighterSide::FighterB));
        assert!(m.restore_point(FighterSide::FighterB));
        assert_eq!(m.active_round.as_ref().unwrap().fighter_b_score, 9);

        // Lock Round 1 in -> official total is now 10 - 9
        let locked_r1 = m.lock_round().unwrap();
        assert_eq!(locked_r1.round_number, 1);
        assert_eq!(m.total_scores(), (10, 9));

        // Undo Round 1 -> back to Round 1, then undo again -> back to Walkout
        assert!(m.undo_last_round());
        assert_eq!(m.active_round.as_ref().unwrap().round_number, 1);
        assert!(m.undo_last_round());
        assert!(m.active_round.as_ref().unwrap().is_walkout());
        assert!(m.walkout_score.is_none());
    }

    #[test]
    fn test_timer_transitions_and_prompts() {
        let mut timer = MatchTimer::new(2, 180, 60);
        assert_eq!(timer.phase, TimerPhase::InRound { round: 1 });

        // Tick 170s -> 10s left warning
        let prompt = timer.tick(Duration::from_secs(170));
        assert_eq!(
            prompt,
            Some(TimerPrompt::TenSecondWarning {
                phase: TimerPhase::InRound { round: 1 }
            })
        );

        // Tick remaining 10s -> transitions to Break
        let prompt = timer.tick(Duration::from_secs(10));
        assert_eq!(
            prompt,
            Some(TimerPrompt::BreakStarted {
                after_round: 1,
                next_round: 2,
                break_duration_secs: 60,
            })
        );
        assert_eq!(
            timer.phase,
            TimerPhase::InBreak {
                after_round: 1,
                next_round: 2
            }
        );

        // Complete break -> transitions to Round 2
        let prompt = timer.tick(Duration::from_secs(60));
        assert_eq!(prompt, Some(TimerPrompt::RoundStarted { round: 2 }));
        assert_eq!(timer.phase, TimerPhase::InRound { round: 2 });

        // Complete Round 2 -> FinalBell
        let prompt = timer.tick(Duration::from_secs(180));
        assert_eq!(prompt, Some(TimerPrompt::FinalBell { final_round: 2 }));
        assert_eq!(timer.phase, TimerPhase::Completed);
    }

    #[test]
    fn test_post_hoc_boxrec_ids() {
        let date = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let mut m = BoxingMatch::new("Joshua", "Fury", date);
        assert_eq!(m.boxrec_id(FighterSide::FighterA), None);
        assert_eq!(m.boxrec_id(FighterSide::FighterB), None);

        // Set BoxRec IDs after match creation
        m.set_boxrec_id(FighterSide::FighterA, " 659461 ");
        m.set_boxrec_id(FighterSide::FighterB, "479205");
        assert_eq!(m.boxrec_id(FighterSide::FighterA), Some("659461"));
        assert_eq!(m.boxrec_id(FighterSide::FighterB), Some("479205"));

        // Clear a BoxRec ID with empty string
        m.set_boxrec_id(FighterSide::FighterA, "   ");
        assert_eq!(m.boxrec_id(FighterSide::FighterA), None);
    }

    #[test]
    fn test_stoppage_and_completion() {
        let date = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let mut m = BoxingMatch::new("Dubois", "Wardley", date);

        // Lock walkout & Round 1
        m.lock_round();
        m.lock_round();
        assert!(!m.is_complete());

        // Deduct a knockdown point in Round 2 before stoppage
        m.deduct_point(FighterSide::FighterB);
        m.deduct_point(FighterSide::FighterB);

        // Corner throws in the towel in Round 2 (RTD win for Fighter A)
        m.finish_match(MatchOutcome {
            method: FinishMethod::Rtd,
            winner: Some(FighterSide::FighterA),
            round: 2,
        });

        assert!(m.is_complete());
        assert!(m.active_round.is_none());
        assert_eq!(m.outcome_summary().as_deref(), Some("Dubois by RTD (R2)"));

        // Editing walkout after a stoppage does not erase the stoppage outcome
        m.open_walkout();
        m.deduct_point(FighterSide::FighterB);
        m.lock_round();
        assert!(m.is_complete());
        assert_eq!(m.outcome_summary().as_deref(), Some("Dubois by RTD (R2)"));
        assert_eq!(m.walkout_score.as_ref().unwrap().fighter_b_score, 9);

        // Undo reopens Round 2 with its partial 10-8 score if stopped by mistake
        assert!(m.undo_last_round());
        assert!(!m.is_complete());
        let active = m.active_round.as_ref().unwrap();
        assert_eq!(active.round_number, 2);
        assert_eq!(active.fighter_a_score, 10);
        assert_eq!(active.fighter_b_score, 8);
    }

    #[test]
    fn test_mid_match_walkout_preserves_active_round() {
        let date = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let mut m = BoxingMatch::new("Usyk", "Fury", date);

        // Lock Walkout & Round 1
        m.lock_round();
        m.lock_round();

        // In Round 2, deduct a point from Fury (10 - 9)
        m.deduct_point(FighterSide::FighterB);
        assert_eq!(m.active_round.as_ref().unwrap().round_number, 2);
        assert_eq!(m.active_round.as_ref().unwrap().fighter_b_score, 9);

        // Jump to Walkout mid-Round 2, score it 10 - 8, and lock Walkout
        m.open_walkout();
        assert!(m.active_round.as_ref().unwrap().is_walkout());
        m.deduct_point(FighterSide::FighterB);
        m.deduct_point(FighterSide::FighterB);
        m.lock_round();

        // Should resume Round 2 with its in-progress 10 - 9 score intact!
        let active = m.active_round.as_ref().unwrap();
        assert_eq!(active.round_number, 2);
        assert_eq!(active.fighter_a_score, 10);
        assert_eq!(active.fighter_b_score, 9);
        assert_eq!(m.walkout_score.as_ref().unwrap().fighter_b_score, 8);
    }

    #[test]
    fn test_v0_1_0_matches_json_backwards_compatibility() {
        // Snapshot of the v0.1.0 matches.json schema (both in-progress and finished matches)
        // Future versions must always be able to deserialize this format without data loss.
        let v0_1_0_json = r#"[
  {
    "id": "60631245-35ba-4a92-ba3f-7c49253bd9a0",
    "fighter_a": "Daniel Dubois",
    "fighter_b": "Fabio Wardley",
    "date": "2026-10-17",
    "scheduled_rounds": 12,
    "round_duration_secs": 180,
    "break_duration_secs": 60,
    "walkout_score": {
      "round_number": 0,
      "fighter_a_score": 9,
      "fighter_b_score": 10
    },
    "locked_rounds": [
      {
        "round_number": 1,
        "fighter_a_score": 10,
        "fighter_b_score": 9
      }
    ],
    "active_round": {
      "round_number": 2,
      "fighter_a_score": 10,
      "fighter_b_score": 9
    }
  },
  {
    "id": "11111111-2222-3333-4444-555555555555",
    "fighter_a": "Oleksandr Usyk",
    "fighter_b": "Tyson Fury",
    "fighter_a_boxrec_id": "659772",
    "fighter_b_boxrec_id": "479205",
    "date": "2024-05-18",
    "scheduled_rounds": 12,
    "round_duration_secs": 180,
    "break_duration_secs": 60,
    "walkout_score": null,
    "locked_rounds": [
      {
        "round_number": 1,
        "fighter_a_score": 10,
        "fighter_b_score": 9
      }
    ],
    "active_round": null,
    "outcome": {
      "method": "decision",
      "winner": "fighter_a",
      "round": 12
    }
  }
]"#;

        let matches: Vec<BoxingMatch> =
            serde_json::from_str(v0_1_0_json).expect("v0.1.0 matches.json must deserialize");
        assert_eq!(matches.len(), 2);

        let m1 = &matches[0];
        assert_eq!(m1.fighter_a, "Daniel Dubois");
        assert_eq!(m1.fighter_b, "Fabio Wardley");
        assert_eq!(m1.total_scores(), (10, 9));
        assert_eq!(m1.active_round.as_ref().unwrap().round_number, 2);
        assert!(!m1.is_complete());

        let m2 = &matches[1];
        assert_eq!(m2.boxrec_id(FighterSide::FighterA), Some("659772"));
        assert!(m2.is_complete());
        assert_eq!(
            m2.outcome_summary().as_deref(),
            Some("Usyk (DEC)")
        );
    }

    #[test]
    fn test_matches_test_json_integrity() {
        let content = std::fs::read_to_string("../../matches.test.json")
            .expect("matches.test.json must exist");
        let matches: Vec<BoxingMatch> =
            serde_json::from_str(&content).expect("matches.test.json must deserialize cleanly");
        assert_eq!(matches.len(), 100);

        let mut fighter_to_id = std::collections::HashMap::new();
        let mut id_to_fighter = std::collections::HashMap::new();
        for m in &matches {
            let id_a = m.fighter_a_boxrec_id.as_deref().expect("Fighter A BoxRec ID");
            let id_b = m.fighter_b_boxrec_id.as_deref().expect("Fighter B BoxRec ID");
            assert!(id_a.chars().all(|c| c.is_ascii_digit()));
            assert!(id_b.chars().all(|c| c.is_ascii_digit()));

            if let Some(prev) = fighter_to_id.insert(m.fighter_a.clone(), id_a.to_string()) {
                assert_eq!(prev, id_a, "Inconsistent BoxRec ID for {}", m.fighter_a);
            }
            if let Some(prev) = fighter_to_id.insert(m.fighter_b.clone(), id_b.to_string()) {
                assert_eq!(prev, id_b, "Inconsistent BoxRec ID for {}", m.fighter_b);
            }
            if let Some(prev_f) = id_to_fighter.insert(id_a.to_string(), m.fighter_a.clone()) {
                assert_eq!(prev_f, m.fighter_a, "Duplicate BoxRec ID {} shared by {} and {}", id_a, prev_f, m.fighter_a);
            }
            if let Some(prev_f) = id_to_fighter.insert(id_b.to_string(), m.fighter_b.clone()) {
                assert_eq!(prev_f, m.fighter_b, "Duplicate BoxRec ID {} shared by {} and {}", id_b, prev_f, m.fighter_b);
            }
        }
        assert_eq!(fighter_to_id.get("Francis Ngannou").map(String::as_str), Some("1170712"));
        assert_eq!(fighter_to_id.get("Anthony Joshua").map(String::as_str), Some("659461"));
        assert_eq!(fighter_to_id.get("Oleksandr Usyk").map(String::as_str), Some("659772"));
        assert_eq!(fighter_to_id.get("Tyson Fury").map(String::as_str), Some("479205"));
    }

    #[test]
    fn test_pkce_rfc7636_s256_challenge() {
        // RFC 7636 Appendix B standard test vector
        let pkce = PkceSession::from_verifier("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
        assert_eq!(
            pkce.code_challenge,
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let url = pkce.authorize_url("my_app_key_123");
        assert!(url.contains("client_id=my_app_key_123"));
        assert!(url.contains("code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("token_access_type=offline"));
    }

    #[test]
    fn test_merge_matches_and_conflict_resolution() {
        let date1 = NaiveDate::from_ymd_opt(2026, 5, 1).unwrap();
        let date2 = NaiveDate::from_ymd_opt(2026, 10, 17).unwrap();

        // Match 1: exists on both devices; remote has more rounds locked, local has BoxRec ID
        let mut m1_local = BoxingMatch::new("Usyk", "Fury", date1);
        m1_local.set_boxrec_id(FighterSide::FighterA, "659772");
        m1_local.lock_round(); // walkout locked

        let mut m1_remote = m1_local.clone();
        m1_remote.fighter_a_boxrec_id = None;
        m1_remote.deduct_point(FighterSide::FighterB);
        m1_remote.lock_round(); // Round 1 locked (10-9)

        // Match 2: only on local
        let m2_local = BoxingMatch::new("Dubois", "Wardley", date2);

        // Match 3: on remote, but deleted locally
        let m3_deleted = BoxingMatch::new("Joshua", "Ngannou", date1);
        let deleted_id = m3_deleted.id;

        let merged = merge_matches(
            &[m1_local.clone(), m2_local.clone()],
            &[m1_remote.clone(), m3_deleted],
            &[deleted_id],
        );

        assert_eq!(merged.len(), 2);
        // Sorted reverse chronologically (date2 first, then date1)
        assert_eq!(merged[0].id, m2_local.id);
        assert_eq!(merged[1].id, m1_local.id);
        // Remote's Round 1 lock won, and local's BoxRec ID was preserved
        assert_eq!(merged[1].locked_rounds.len(), 1);
        assert_eq!(merged[1].total_scores(), (10, 9));
        assert_eq!(merged[1].boxrec_id(FighterSide::FighterA), Some("659772"));
    }

    #[test]
    fn test_dropbox_client_sync_and_token_refresh() {
        use std::sync::Mutex;

        struct MockTransport {
            calls: Mutex<Vec<(String, Vec<(String, String)>, String)>>,
            remote_json: Mutex<Option<String>>,
            fail_first_download_401: Mutex<bool>,
        }

        impl DropboxTransport for MockTransport {
            fn post(
                &self,
                url: &str,
                headers: &[(&str, &str)],
                body: &[u8],
            ) -> Result<HttpResponse, DropboxError> {
                let hdrs: Vec<(String, String)> = headers
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect();
                let body_str = String::from_utf8_lossy(body).to_string();
                self.calls
                    .lock()
                    .unwrap()
                    .push((url.to_string(), hdrs, body_str.clone()));

                if url == dropbox::DROPBOX_TOKEN_URL {
                    return Ok(HttpResponse {
                        status: 200,
                        body: r#"{"access_token":"fresh_token_abc","refresh_token":"ref_xyz","expires_in":14400}"#.to_string(),
                    });
                }
                if url == dropbox::DROPBOX_DOWNLOAD_URL {
                    let mut fail = self.fail_first_download_401.lock().unwrap();
                    if *fail {
                        *fail = false;
                        return Ok(HttpResponse {
                            status: 401,
                            body: r#"{"error_summary":"expired_access_token/..."}"#.to_string(),
                        });
                    }
                    let rem = self.remote_json.lock().unwrap();
                    return match &*rem {
                        Some(json) => Ok(HttpResponse {
                            status: 200,
                            body: json.clone(),
                        }),
                        None => Ok(HttpResponse {
                            status: 409,
                            body: r#"{"error_summary":"path/not_found/..."}"#.to_string(),
                        }),
                    };
                }
                if url == dropbox::DROPBOX_UPLOAD_URL {
                    *self.remote_json.lock().unwrap() = Some(body_str);
                    return Ok(HttpResponse {
                        status: 200,
                        body: r#"{"name":"matches.json"}"#.to_string(),
                    });
                }
                 unreachable!()
            }
        }

        let transport = MockTransport {
            calls: Mutex::new(Vec::new()),
            remote_json: Mutex::new(None),
            fail_first_download_401: Mutex::new(true),
        };
        let client = DropboxClient::new(transport);

        let mut settings = DropboxSettings {
            enabled: true,
            app_key: "app_123".to_string(),
            access_token: Some("expired_token".to_string()),
            refresh_token: Some("refresh_999".to_string()),
            remote_path: "/matches.json".to_string(),
            deleted_match_ids: Vec::new(),
        };

        let m = BoxingMatch::new(
            "Daniel Dubois",
            "Fabio Wardley",
            NaiveDate::from_ymd_opt(2026, 10, 17).unwrap(),
        );
        let outcome = client.sync_matches(&mut settings, &[m.clone()]).unwrap();
        assert!(outcome.token_refreshed);
        assert!(outcome.remote_updated);
        assert!(!outcome.local_updated);
        assert_eq!(settings.access_token.as_deref(), Some("fresh_token_abc"));
        assert_eq!(outcome.matches.len(), 1);
    }

    #[test]
    fn test_undo_and_restore_win_over_stale_remote_during_dropbox_sync() {
        let date = NaiveDate::from_ymd_opt(2026, 5, 1).unwrap();

        // 1. Undo last locked round must not be reverted by stale remote copy
        let mut local = BoxingMatch::new("Usyk", "Fury", date);
        local.lock_round(); // walkout
        local.deduct_point(FighterSide::FighterB);
        local.lock_round(); // R1 10-9
        let remote_before_undo = local.clone();

        assert!(local.undo_last_round());
        assert!(local.locked_rounds.is_empty());
        assert_eq!(local.active_round.as_ref().unwrap().round_number, 1);

        let merged = merge_matches(&[local.clone()], &[remote_before_undo], &[]);
        assert_eq!(merged.len(), 1);
        assert!(
            merged[0].locked_rounds.is_empty(),
            "Local undo must win over stale remote snapshot"
        );
        assert_eq!(merged[0].active_round.as_ref().unwrap().round_number, 1);

        // 2. Restoring a point must not be reverted by stale remote deduction
        let mut local2 = BoxingMatch::new("Joshua", "Dubois", date);
        local2.lock_round(); // walkout
        assert!(local2.deduct_point(FighterSide::FighterB));
        let remote_before_restore = local2.clone();

        assert!(local2.restore_point(FighterSide::FighterB));
        let merged2 = merge_matches(&[local2], &[remote_before_restore], &[]);
        assert_eq!(
            merged2[0].active_round.as_ref().unwrap().fighter_b_score,
            10,
            "Local point restoration must win over stale remote deduction"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_settings_repository_saves_with_0600_permissions_on_unix() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("boxing-settings-perm-{}", uuid::Uuid::new_v4()));
        let settings_path = dir.join("settings.json");
        let repo = JsonSettingsRepository::new(&settings_path);

        let mut settings = AppSettings::default();
        settings.dropbox.enabled = true;
        settings.dropbox.app_key = "app_key_secret".to_string();
        settings.dropbox.access_token = Some("access_secret".to_string());
        settings.dropbox.refresh_token = Some("refresh_secret".to_string());

        repo.save(&settings).expect("save settings");
        let mode = std::fs::metadata(&settings_path)
            .expect("settings metadata")
            .permissions()
            .mode()
            & 0o777;
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(
            mode, 0o600,
            "settings.json containing OAuth tokens must be owner-only (0600), got {:o}",
            mode
        );
    }

    #[test]
    fn test_curl_config_keeps_secrets_out_of_argv_and_escapes_headers() {
        let secret_token = "sl.SECRET_BEARER_TOKEN_XYZ_999";
        let headers = [
            ("Authorization", format!("Bearer {}", secret_token)),
            (
                "Dropbox-API-Arg",
                "{\"path\":\"/matches.json\"}\r\nX-Injected: evil".to_string(),
            ),
        ];
        let header_refs: Vec<(&str, &str)> = headers
            .iter()
            .map(|(k, v)| (*k, v.as_str()))
            .collect();

        let cfg = build_curl_config(&header_refs);
        assert!(cfg.contains(&format!("header = \"Authorization: Bearer {}\"", secret_token)));
        assert!(cfg.contains(r#"header = "Dropbox-API-Arg: {\"path\":\"/matches.json\"}X-Injected: evil""#));
        assert!(!cfg.contains('\r'));

        let cfg_path = std::path::Path::new("/tmp/fake-hdr.cfg");
        let body_path = std::path::Path::new("/tmp/fake-body.tmp");
        let args = build_curl_args(cfg_path, Some(body_path), dropbox::DROPBOX_UPLOAD_URL);
        assert!(args.iter().any(|a| a == "-K"));
        let expected_data_arg = format!("@{}", body_path.display());
        assert!(args.iter().any(|a| a == &expected_data_arg));
        assert!(
            !args.iter().any(|a| a.contains("Bearer") || a.contains(secret_token)),
            "OAuth Bearer token must never appear in curl argv"
        );
    }

    #[test]
    fn test_curl_temp_file_guard_handles_large_payloads_and_cleans_up() {
        // Larger than typical 64 KiB OS pipe buffer (matches.test.json is ~148 KiB)
        let payload = vec![b'x'; 200_000];
        let path_copy;
        {
            let guard = TempFileGuard::create_private("boxing-test-large", "tmp", &payload)
                .expect("create private temp file");
            path_copy = guard.path().to_path_buf();
            assert!(path_copy.exists());
            let written = std::fs::read(&path_copy).expect("read back payload");
            assert_eq!(written.len(), 200_000);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&path_copy)
                    .expect("metadata")
                    .permissions()
                    .mode()
                    & 0o777;
                assert_eq!(mode, 0o600, "Temp files holding tokens/payloads must be 0600");
            }
        }
        assert!(
            !path_copy.exists(),
            "TempFileGuard must delete temp file automatically on drop"
        );
    }

    #[test]
    fn test_boxrec_search_client_parses_wikidata_p1967_offline_issue_28() {
        struct MockBoxRecTransport;
        impl BoxRecSearchTransport for MockBoxRecTransport {
            fn get(&self, url: &str) -> Result<dropbox::HttpResponse, BoxRecSearchError> {
                if url.contains("list=search") {
                    if url.contains("fail500") {
                        return Ok(dropbox::HttpResponse {
                            status: 500,
                            body: "upstream error".to_string(),
                        });
                    }
                    Ok(dropbox::HttpResponse {
                        status: 200,
                        body: r#"{
                            "query": {
                                "search": [
                                    {"title": "Q2072909"},
                                    {"title": "Q9999999"},
                                    {"title": "Q28842567"}
                                ]
                            }
                        }"#
                        .to_string(),
                    })
                } else if url.contains("action=wbgetentities") {
                    Ok(dropbox::HttpResponse {
                        status: 200,
                        body: r#"{
                            "entities": {
                                "Q28842567": {
                                    "labels": {"en": {"value": "Daniel Dubois"}},
                                    "descriptions": {"en": {"value": "British boxer"}},
                                    "claims": {
                                        "P1967": [{"mainsnak": {"datavalue": {"value": "787430"}}}]
                                    }
                                },
                                "Q9999999": {
                                    "labels": {"en": {"value": "Invalid Entry"}},
                                    "claims": {
                                        "P1967": [{"mainsnak": {"datavalue": {"value": "not-digits"}}}]
                                    }
                                },
                                "Q2072909": {
                                    "labels": {"en": {"value": "Oleksandr Usyk"}},
                                    "descriptions": {"en": {"value": "Ukrainian boxer"}},
                                    "claims": {
                                        "P1967": [{"mainsnak": {"datavalue": {"value": "659772"}}}]
                                    }
                                }
                            }
                        }"#
                        .to_string(),
                    })
                } else {
                    Err(BoxRecSearchError::Network(format!("unexpected URL: {}", url)))
                }
            }
        }

        let client = BoxRecSearchClient::new(MockBoxRecTransport);

        // Empty query fails cleanly without touching network
        assert!(matches!(
            client.search_fighters("   ", 8),
            Err(BoxRecSearchError::EmptyQuery)
        ));

        // Non-200 surfaces typed API error
        assert!(matches!(
            client.search_fighters("fail500", 8),
            Err(BoxRecSearchError::Api { status: 500, .. })
        ));

        // Parses P1967 entities, skips invalid non-digit IDs, and preserves Wikidata search order
        let results = client.search_fighters("Usyk", 8).expect("search fighters");
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].full_name, "Oleksandr Usyk");
        assert_eq!(results[0].boxrec_id, "659772");
        assert_eq!(results[0].description.as_deref(), Some("Ukrainian boxer"));
        assert_eq!(results[1].full_name, "Daniel Dubois");
        assert_eq!(results[1].boxrec_id, "787430");
    }

    #[test]
    fn test_boxrec_local_fighter_search_deduplicates_and_ranks_prefix_matches() {
        let date = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let mut m1 = BoxingMatch::new("Oleksandr Usyk", "Daniel Dubois", date);
        m1.set_boxrec_id(FighterSide::FighterA, "659772");
        m1.set_boxrec_id(FighterSide::FighterB, "787430");

        let mut m2 = BoxingMatch::new("Daniel Dubois", "Anthony Joshua", date);
        m2.set_boxrec_id(FighterSide::FighterA, "787430"); // duplicate ID across fights
        // Joshua intentionally has no BoxRec ID

        let mut m3 = BoxingMatch::new("Dubois Junior", "Tyson Fury", date);
        m3.set_boxrec_id(FighterSide::FighterA, "111222");
        m3.set_boxrec_id(FighterSide::FighterB, "479205");

        let local = search_local_fighters(&[m1, m2, m3], "dubois", 8);
        assert_eq!(local.len(), 2, "Duplicate BoxRec IDs must be deduplicated");
        // Prefix match ("Dubois Junior") ranks ahead of surname prefix ("Daniel Dubois")
        assert_eq!(local[0].full_name, "Dubois Junior");
        assert_eq!(local[0].boxrec_id, "111222");
        assert_eq!(local[1].full_name, "Daniel Dubois");
        assert_eq!(local[1].boxrec_id, "787430");

        // Merging prefers remote metadata while retaining local-only fighters
        let remote = vec![BoxRecFighter {
            full_name: "Daniel Dubois".to_string(),
            boxrec_id: "787430".to_string(),
            description: Some("British heavyweight boxer".to_string()),
        }];
        let merged = merge_fighter_results(local, remote, 8);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].boxrec_id, "787430");
        assert_eq!(
            merged[0].description.as_deref(),
            Some("British heavyweight boxer")
        );
        assert_eq!(merged[1].boxrec_id, "111222");
    }
}
