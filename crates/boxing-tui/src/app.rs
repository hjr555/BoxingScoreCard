use boxing_core::{
    fighter_last_name, merge_fighter_results, merge_matches, search_local_fighters, AppSettings,
    BoxRecFighter, BoxingMatch, DropboxClient, FighterSide, FinishMethod, JsonMatchRepository,
    JsonSettingsRepository, MatchOutcome, MatchTimer, PkceSession, ScoringService, SyncOutcome,
    TimerPhase, TimerPrompt, DEFAULT_DROPBOX_REMOTE_PATH, DEFAULT_SCHEDULED_ROUNDS,
};
use chrono::{Local, Months, NaiveDate};
use std::{
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub const APP_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
pub const RELEASES_URL: &str = "https://github.com/hjr555/BoxingScoreCard/releases/latest";
const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/hjr555/BoxingScoreCard/releases/latest";

pub fn parse_semver(version: &str) -> Option<(u32, u32, u32)> {
    let trimmed = version
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?;
    let mut parts = trimmed.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    Some((major, minor, patch))
}

fn extract_json_tag_name(json: &str) -> Option<String> {
    let key = "\"tag_name\"";
    let pos = json.find(key)?;
    let after_key = &json[pos + key.len()..];
    let colon = after_key.find(':')?;
    let after_colon = after_key[colon + 1..].trim_start();
    if !after_colon.starts_with('"') {
        return None;
    }
    let rest = &after_colon[1..];
    let end_quote = rest.find('"')?;
    Some(rest[..end_quote].trim().to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    NewMatch,
    Scoring,
    EditBoxRec,
    FinishMatch,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsField {
    DropboxEnabled,
    AppKey,
    AuthCodeOrToken,
    RemotePath,
    Actions,
}

impl SettingsField {
    pub fn next(self) -> Self {
        match self {
            SettingsField::DropboxEnabled => SettingsField::AppKey,
            SettingsField::AppKey => SettingsField::AuthCodeOrToken,
            SettingsField::AuthCodeOrToken => SettingsField::RemotePath,
            SettingsField::RemotePath => SettingsField::Actions,
            SettingsField::Actions => SettingsField::DropboxEnabled,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            SettingsField::DropboxEnabled => SettingsField::Actions,
            SettingsField::AppKey => SettingsField::DropboxEnabled,
            SettingsField::AuthCodeOrToken => SettingsField::AppKey,
            SettingsField::RemotePath => SettingsField::AuthCodeOrToken,
            SettingsField::Actions => SettingsField::RemotePath,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsAction {
    Authorize,
    SyncNow,
    ClearToken,
}

impl SettingsAction {
    pub fn next(self) -> Self {
        match self {
            SettingsAction::Authorize => SettingsAction::SyncNow,
            SettingsAction::SyncNow => SettingsAction::ClearToken,
            SettingsAction::ClearToken => SettingsAction::Authorize,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            SettingsAction::Authorize => SettingsAction::ClearToken,
            SettingsAction::SyncNow => SettingsAction::Authorize,
            SettingsAction::ClearToken => SettingsAction::SyncNow,
        }
    }
}

#[derive(Debug, Clone)]
pub enum DropboxBgEvent {
    OAuthAndSyncComplete {
        access_token: String,
        refresh_token: Option<String>,
        outcome: SyncOutcome,
    },
    SyncComplete {
        refreshed_access_token: Option<String>,
        outcome: SyncOutcome,
    },
    Error(String),
}

#[derive(Debug, Clone)]
pub enum BoxRecSearchBgEvent {
    Results {
        side: FighterSide,
        query: String,
        fighters: Vec<BoxRecFighter>,
    },
    Error {
        side: FighterSide,
        query: String,
        message: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormField {
    FighterA,
    FighterB,
    Date,
    Rounds,
}

impl FormField {
    pub fn next(self) -> Self {
        match self {
            FormField::FighterA => FormField::FighterB,
            FormField::FighterB => FormField::Date,
            FormField::Date => FormField::Rounds,
            FormField::Rounds => FormField::FighterA,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            FormField::FighterA => FormField::Rounds,
            FormField::FighterB => FormField::FighterA,
            FormField::Date => FormField::FighterB,
            FormField::Rounds => FormField::Date,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishField {
    Method,
    Winner,
    Round,
}

impl FinishField {
    pub fn next(self) -> Self {
        match self {
            FinishField::Method => FinishField::Winner,
            FinishField::Winner => FinishField::Round,
            FinishField::Round => FinishField::Method,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            FinishField::Method => FinishField::Round,
            FinishField::Winner => FinishField::Method,
            FinishField::Round => FinishField::Winner,
        }
    }
}

pub struct App {
    pub service: ScoringService<JsonMatchRepository>,
    pub screen: Screen,
    pub previous_screen: Screen,
    pub matches: Vec<BoxingMatch>,
    pub selected_match_idx: usize,
    pub current_match: Option<BoxingMatch>,
    pub timer: Option<MatchTimer>,
    pub status_message: String,
    pub modal_error: Option<String>,
    pub alert_until: Option<Instant>,
    pub scorecard_scroll: Option<usize>,
    pub should_quit: bool,
    pub confirm_delete_id: Option<Uuid>,
    pub clickable_links: Vec<(u16, u16, u16, String)>,
    pub latest_release_version: Option<String>,
    pub release_check_rx: Option<Receiver<String>>,

    // New match form state (minimal, fast: no BoxRec required)
    pub form_field: FormField,
    pub input_fighter_a: String,
    pub input_fighter_b: String,
    pub input_new_boxrec_a: Option<String>,
    pub input_new_boxrec_b: Option<String>,
    pub input_date: NaiveDate,
    pub input_rounds: u8,

    // Inline BoxRec fighter search overlay state (New Match modal)
    pub boxrec_search_open: bool,
    pub boxrec_search_side: FighterSide,
    pub boxrec_search_query: String,
    pub boxrec_search_loading: bool,
    pub boxrec_search_error: Option<String>,
    pub boxrec_search_results: Vec<BoxRecFighter>,
    pub boxrec_search_idx: usize,
    pub boxrec_search_rx: Option<Receiver<BoxRecSearchBgEvent>>,

    // Post-hoc BoxRec ID editor state
    pub boxrec_target_match_id: Option<Uuid>,
    pub boxrec_target_title: String,
    pub boxrec_fighter_a_name: String,
    pub boxrec_fighter_b_name: String,
    pub boxrec_side: FighterSide,
    pub input_boxrec_a: String,
    pub input_boxrec_b: String,

    // Stoppage / Finish Match modal state
    pub finish_target_match_id: Option<Uuid>,
    pub finish_target_title: String,
    pub finish_fighter_a_name: String,
    pub finish_fighter_b_name: String,
    pub finish_cards_summary: String,
    pub finish_max_rounds: u8,
    pub finish_field: FinishField,
    pub finish_method: FinishMethod,
    pub finish_winner: Option<FighterSide>,
    pub finish_round: u8,

    // Settings & Dropbox sync state
    pub settings_repo: Option<JsonSettingsRepository>,
    pub settings: AppSettings,
    pub settings_field: SettingsField,
    pub settings_action: SettingsAction,
    pub input_dropbox_enabled: bool,
    pub input_dropbox_app_key: String,
    pub input_dropbox_token: String,
    pub input_dropbox_remote_path: String,
    pub pkce_session: Option<PkceSession>,
    pub sync_status: String,
    pub dropbox_event_rx: Option<Receiver<DropboxBgEvent>>,
    pub dropbox_sync_disabled_for_test: bool,
    pub sync_in_flight: bool,
    pub sync_pending: bool,
    pub show_guide: bool,
}

impl App {
    pub fn new(service: ScoringService<JsonMatchRepository>) -> Self {
        let (matches, init_status, init_alert) = match service.list_matches() {
            Ok(list) => (list, "Ready".to_string(), None),
            Err(e) => (
                Vec::new(),
                format!("Warning — failed to read matches file: {}", e),
                Some(Instant::now() + Duration::from_secs(6)),
            ),
        };
        let today = Local::now().date_naive();
        Self {
            service,
            screen: Screen::Home,
            previous_screen: Screen::Home,
            matches,
            selected_match_idx: 0,
            current_match: None,
            timer: None,
            status_message: init_status,
            modal_error: None,
            alert_until: init_alert,
            scorecard_scroll: None,
            should_quit: false,
            confirm_delete_id: None,
            clickable_links: Vec::new(),
            latest_release_version: None,
            release_check_rx: None,
            form_field: FormField::FighterA,
            input_fighter_a: String::new(),
            input_fighter_b: String::new(),
            input_new_boxrec_a: None,
            input_new_boxrec_b: None,
            input_date: today,
            input_rounds: DEFAULT_SCHEDULED_ROUNDS,
            boxrec_search_open: false,
            boxrec_search_side: FighterSide::FighterA,
            boxrec_search_query: String::new(),
            boxrec_search_loading: false,
            boxrec_search_error: None,
            boxrec_search_results: Vec::new(),
            boxrec_search_idx: 0,
            boxrec_search_rx: None,
            boxrec_target_match_id: None,
            boxrec_target_title: String::new(),
            boxrec_fighter_a_name: String::new(),
            boxrec_fighter_b_name: String::new(),
            boxrec_side: FighterSide::FighterA,
            input_boxrec_a: String::new(),
            input_boxrec_b: String::new(),
            finish_target_match_id: None,
            finish_target_title: String::new(),
            finish_fighter_a_name: String::new(),
            finish_fighter_b_name: String::new(),
            finish_cards_summary: String::new(),
            finish_max_rounds: DEFAULT_SCHEDULED_ROUNDS,
            finish_field: FinishField::Method,
            finish_method: FinishMethod::Tko,
            finish_winner: Some(FighterSide::FighterA),
            finish_round: 1,
            settings_repo: None,
            settings: AppSettings::default(),
            settings_field: SettingsField::DropboxEnabled,
            settings_action: SettingsAction::Authorize,
            input_dropbox_enabled: false,
            input_dropbox_app_key: String::new(),
            input_dropbox_token: String::new(),
            input_dropbox_remote_path: DEFAULT_DROPBOX_REMOTE_PATH.to_string(),
            pkce_session: None,
            sync_status: "Not configured".to_string(),
            dropbox_event_rx: None,
            dropbox_sync_disabled_for_test: false,
            sync_in_flight: false,
            sync_pending: false,
            show_guide: false,
        }
    }

    pub fn disable_dropbox_sync_for_test(&mut self) {
        self.dropbox_sync_disabled_for_test = true;
        self.settings_repo = None;
        self.settings.dropbox.enabled = false;
        self.sync_status = "Disabled (--test)".to_string();
    }

    pub fn load_settings(&mut self, repo: JsonSettingsRepository) {
        if let Ok(loaded) = repo.load() {
            self.settings = loaded;
        }
        self.settings_repo = Some(repo);
        self.show_guide = !self.settings.welcome_dismissed;
        self.refresh_sync_status_label();
    }

    pub fn toggle_guide(&mut self) {
        if self.show_guide {
            self.dismiss_guide();
        } else {
            self.show_guide = true;
        }
    }

    pub fn dismiss_guide(&mut self) {
        self.show_guide = false;
        if !self.settings.welcome_dismissed {
            self.settings.welcome_dismissed = true;
            self.save_settings();
        }
    }

    pub fn save_settings(&mut self) {
        if let Some(ref repo) = self.settings_repo {
            if let Err(e) = repo.save(&self.settings) {
                self.status_message = format!("Settings save error: {}", e);
            }
        }
    }

    pub fn refresh_sync_status_label(&mut self) {
        if self.dropbox_sync_disabled_for_test {
            self.sync_status = "Disabled (--test)".to_string();
        } else if !self.settings.dropbox.is_configured() {
            self.sync_status = "Not configured".to_string();
        } else if !self.settings.dropbox.enabled {
            self.sync_status = "Paused".to_string();
        } else if self.sync_status == "Not configured" || self.sync_status == "Paused" {
            self.sync_status = "Ready".to_string();
        }
    }

    pub fn open_settings(&mut self) {
        self.confirm_delete_id = None;
        self.modal_error = None;
        self.previous_screen = self.screen;
        self.settings_field = SettingsField::DropboxEnabled;
        self.settings_action = SettingsAction::Authorize;
        self.input_dropbox_enabled = self.settings.dropbox.enabled;
        self.input_dropbox_app_key = self.settings.dropbox.app_key.clone();
        self.input_dropbox_token.clear();
        self.input_dropbox_remote_path = self.settings.dropbox.normalized_remote_path();
        self.pkce_session = None;
        self.refresh_sync_status_label();
        self.screen = Screen::Settings;
        self.status_message = "Settings".to_string();
    }

    /// Generates an OAuth2 PKCE session for the entered Dropbox App Key and returns the browser authorization URL.
    pub fn start_dropbox_oauth(&mut self) -> Option<String> {
        let app_key = self.input_dropbox_app_key.trim().to_string();
        if app_key.is_empty() {
            self.settings_field = SettingsField::AppKey;
            let msg = "Enter your Dropbox App Key first.".to_string();
            self.modal_error = Some(msg.clone());
            self.status_message = msg;
            return None;
        }
        let pkce = PkceSession::generate();
        let url = pkce.authorize_url(&app_key);
        self.pkce_session = Some(pkce);
        self.input_dropbox_enabled = true;
        self.settings_field = SettingsField::AuthCodeOrToken;
        let msg = "Browser opened — paste authorization code below, then press Enter.".to_string();
        self.modal_error = Some(msg.clone());
        self.status_message = msg;
        Some(url)
    }

    /// Clears stored Dropbox OAuth/access tokens and persists the updated settings.
    pub fn clear_dropbox_tokens(&mut self) {
        self.settings.dropbox.access_token = None;
        self.settings.dropbox.refresh_token = None;
        self.input_dropbox_token.clear();
        self.pkce_session = None;
        self.save_settings();
        self.refresh_sync_status_label();
        let msg = "Saved Dropbox tokens cleared.".to_string();
        self.modal_error = Some(msg.clone());
        self.status_message = msg;
    }

    /// Applies current Settings form inputs to `self.settings` and persists them.
    /// Returns `Some((auth_code, code_verifier))` if an OAuth2 PKCE exchange should run.
    pub fn apply_settings_form_to_settings(&mut self) -> Option<(String, String)> {
        self.modal_error = None;
        self.settings.dropbox.enabled = self.input_dropbox_enabled;
        self.settings.dropbox.app_key = self.input_dropbox_app_key.trim().to_string();
        let remote = self.input_dropbox_remote_path.trim();
        self.settings.dropbox.remote_path = if remote.is_empty() {
            DEFAULT_DROPBOX_REMOTE_PATH.to_string()
        } else if remote.starts_with('/') {
            remote.to_string()
        } else {
            format!("/{}", remote)
        };

        let token_input = self.input_dropbox_token.trim().to_string();
        let pkce = self.pkce_session.take();

        if !token_input.is_empty() {
            if let Some(pkce_session) = pkce {
                if !self.settings.dropbox.app_key.is_empty() {
                    self.settings.dropbox.enabled = true;
                    self.input_dropbox_token.clear();
                    self.save_settings();
                    self.refresh_sync_status_label();
                    return Some((token_input, pkce_session.code_verifier));
                }
            }
            // Direct access token input replaces any previous OAuth2 refresh token
            // while respecting the user's explicit Enabled/Disabled toggle.
            self.settings.dropbox.access_token = Some(token_input);
            self.settings.dropbox.refresh_token = None;
            self.input_dropbox_token.clear();
        }

        self.save_settings();
        self.refresh_sync_status_label();
        None
    }

    pub fn submit_settings(&mut self) {
        let oauth_exchange = self.apply_settings_form_to_settings();
        self.screen = Screen::Home;
        if self.dropbox_sync_disabled_for_test {
            self.status_message = "Settings saved (Dropbox sync disabled in --test mode).".to_string();
            return;
        }
        if let Some((auth_code, verifier)) = oauth_exchange {
            self.spawn_dropbox_oauth_and_sync(auth_code, verifier);
            return;
        }
        if self.settings.dropbox.is_active() {
            self.spawn_dropbox_sync();
            self.status_message = "Settings saved — syncing with Dropbox...".to_string();
        } else {
            self.status_message = "Settings saved.".to_string();
        }
    }

    /// Applies unsaved Settings form inputs and immediately triggers a Dropbox sync (or OAuth exchange).
    pub fn sync_now_from_settings(&mut self) {
        if self.dropbox_sync_disabled_for_test {
            self.sync_status = "Disabled (--test)".to_string();
            self.modal_error = Some("Dropbox sync is disabled in --test mode.".to_string());
            return;
        }
        if let Some((auth_code, verifier)) = self.apply_settings_form_to_settings() {
            self.spawn_dropbox_oauth_and_sync(auth_code, verifier);
        } else {
            self.spawn_dropbox_sync();
        }
    }

    pub fn ensure_matches_sorted_preserving_selection(&mut self) {
        if self
            .matches
            .windows(2)
            .all(|w| (w[0].date, w[1].id) >= (w[1].date, w[0].id))
        {
            return;
        }
        let selected_id = self.matches.get(self.selected_match_idx).map(|m| m.id);
        self.matches
            .sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));
        if let Some(id) = selected_id {
            if let Some(pos) = self.matches.iter().position(|m| m.id == id) {
                self.selected_match_idx = pos;
                return;
            }
        }
        if self.selected_match_idx >= self.matches.len() {
            self.selected_match_idx = self.matches.len().saturating_sub(1);
        }
    }

    pub fn reload_matches(&mut self) {
        let selected_id = self.matches.get(self.selected_match_idx).map(|m| m.id);
        match self.service.list_matches() {
            Ok(list) => {
                self.matches = list;
                if let Some(id) = selected_id {
                    if let Some(pos) = self.matches.iter().position(|m| m.id == id) {
                        self.selected_match_idx = pos;
                        return;
                    }
                }
                if self.matches.is_empty() {
                    self.selected_match_idx = 0;
                } else if self.selected_match_idx >= self.matches.len() {
                    self.selected_match_idx = self.matches.len() - 1;
                }
            }
            Err(e) => {
                self.status_message = format!("Storage error: {}", e);
                self.alert_until = Some(Instant::now() + Duration::from_secs(4));
            }
        }
    }

    /// Saves `current_match` to disk and updates the in-memory `matches` list without a redundant file read.
    /// Surfaces any I/O error to `status_message`.
    fn save_current_match(&mut self) -> bool {
        let Some(ref m) = self.current_match else {
            return false;
        };
        match self.service.save_match(m) {
            Ok(()) => {
                let selected_id = self.matches.get(self.selected_match_idx).map(|item| item.id);
                if let Some(existing) = self.matches.iter_mut().find(|item| item.id == m.id) {
                    *existing = m.clone();
                } else {
                    self.matches.push(m.clone());
                }
                self.matches
                    .sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));
                if let Some(id) = selected_id {
                    if let Some(pos) = self.matches.iter().position(|item| item.id == id) {
                        self.selected_match_idx = pos;
                    }
                }
                self.spawn_dropbox_sync_if_active();
                true
            }
            Err(e) => {
                self.status_message = format!("Save failed: {}", e);
                self.alert_until = Some(Instant::now() + Duration::from_secs(4));
                false
            }
        }
    }

    pub fn request_delete_selected_match(&mut self) {
        let Some(m) = self.matches.get(self.selected_match_idx) else {
            self.confirm_delete_id = None;
            return;
        };
        let id = m.id;
        let title = m.title();

        if self.confirm_delete_id == Some(id) {
            self.confirm_delete_id = None;
            match self.service.delete_match(id) {
                Ok(()) => {
                    self.settings.dropbox.record_deleted_match(id);
                    self.save_settings();
                    self.reload_matches();
                    self.spawn_dropbox_sync_if_active();
                    self.status_message = format!("Deleted {}", title);
                    self.alert_until = Some(Instant::now() + Duration::from_secs(3));
                }
                Err(e) => {
                    self.status_message = format!("Delete failed: {}", e);
                    self.alert_until = Some(Instant::now() + Duration::from_secs(4));
                }
            }
        } else {
            self.confirm_delete_id = Some(id);
            self.status_message = format!(
                "Delete '{}'? [Y]/[D] Confirm  [Esc] Cancel",
                title
            );
        }
    }

    pub fn open_new_match_form(&mut self) {
        self.confirm_delete_id = None;
        self.modal_error = None;
        self.form_field = FormField::FighterA;
        self.input_fighter_a.clear();
        self.input_fighter_b.clear();
        self.input_new_boxrec_a = None;
        self.input_new_boxrec_b = None;
        self.input_date = Local::now().date_naive();
        self.input_rounds = DEFAULT_SCHEDULED_ROUNDS;
        self.close_boxrec_search();
        self.screen = Screen::NewMatch;
        self.status_message = "New match".to_string();
    }

    pub fn close_boxrec_search(&mut self) {
        self.boxrec_search_open = false;
        self.boxrec_search_loading = false;
        self.boxrec_search_error = None;
        self.boxrec_search_results.clear();
        self.boxrec_search_idx = 0;
        self.boxrec_search_rx = None;
    }

    pub fn start_new_match_boxrec_search(&mut self) {
        let (side, raw_query) = match self.form_field {
            FormField::FighterA => (FighterSide::FighterA, self.input_fighter_a.as_str()),
            FormField::FighterB => (FighterSide::FighterB, self.input_fighter_b.as_str()),
            FormField::Date | FormField::Rounds => return,
        };
        let query = raw_query.trim().to_string();
        if query.is_empty() {
            self.modal_error = Some("Type a fighter name before searching BoxRec.".to_string());
            return;
        }

        self.modal_error = None;
        let local = search_local_fighters(&self.matches, &query, 8);
        self.boxrec_search_open = true;
        self.boxrec_search_side = side;
        self.boxrec_search_query = query.clone();
        self.boxrec_search_error = None;
        self.boxrec_search_results = local;
        self.boxrec_search_idx = 0;

        #[cfg(not(test))]
        {
            self.boxrec_search_loading = true;
            let (tx, rx) = mpsc::channel();
            self.boxrec_search_rx = Some(rx);
            let query_bg = query;
            thread::spawn(move || {
                let client = boxing_core::BoxRecSearchClient::default();
                match client.search_fighters(&query_bg, 8) {
                    Ok(fighters) => {
                        let _ = tx.send(BoxRecSearchBgEvent::Results {
                            side,
                            query: query_bg,
                            fighters,
                        });
                    }
                    Err(err) => {
                        let _ = tx.send(BoxRecSearchBgEvent::Error {
                            side,
                            query: query_bg,
                            message: err.to_string(),
                        });
                    }
                }
            });
        }

        #[cfg(test)]
        {
            self.boxrec_search_loading = false;
            self.boxrec_search_rx = None;
        }
    }

    pub fn poll_boxrec_search_events(&mut self) {
        let recv_res = match self.boxrec_search_rx {
            Some(ref rx) => rx.try_recv(),
            None => return,
        };
        let event = match recv_res {
            Ok(ev) => ev,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.boxrec_search_rx = None;
                self.boxrec_search_loading = false;
                if self.boxrec_search_results.is_empty() {
                    self.boxrec_search_error = Some("BoxRec search interrupted.".to_string());
                }
                return;
            }
        };
        self.boxrec_search_rx = None;
        self.boxrec_search_loading = false;

        match event {
            BoxRecSearchBgEvent::Results {
                side,
                query,
                fighters,
            } => {
                if !self.boxrec_search_open
                    || self.boxrec_search_side != side
                    || self.boxrec_search_query != query
                {
                    return;
                }
                let local = search_local_fighters(&self.matches, &query, 8);
                let merged = merge_fighter_results(local, fighters, 8);
                self.boxrec_search_results = merged;
                if self.boxrec_search_results.is_empty() {
                    self.boxrec_search_idx = 0;
                    self.boxrec_search_error =
                        Some(format!("No BoxRec fighters found for \"{}\".", query));
                } else {
                    self.boxrec_search_idx = self
                        .boxrec_search_idx
                        .min(self.boxrec_search_results.len() - 1);
                    self.boxrec_search_error = None;
                }
            }
            BoxRecSearchBgEvent::Error {
                side,
                query,
                message,
            } => {
                if !self.boxrec_search_open
                    || self.boxrec_search_side != side
                    || self.boxrec_search_query != query
                {
                    return;
                }
                self.boxrec_search_error = Some(message);
            }
        }
    }

    pub fn apply_selected_boxrec_fighter(&mut self) {
        let Some(selected) = self.boxrec_search_results.get(self.boxrec_search_idx).cloned() else {
            return;
        };
        let side = self.boxrec_search_side;
        match side {
            FighterSide::FighterA => {
                self.input_fighter_a = selected.full_name.clone();
                self.input_new_boxrec_a = Some(selected.boxrec_id.clone());
                if self.input_fighter_b.trim().is_empty() {
                    self.form_field = FormField::FighterB;
                }
            }
            FighterSide::FighterB => {
                self.input_fighter_b = selected.full_name.clone();
                self.input_new_boxrec_b = Some(selected.boxrec_id.clone());
            }
        }
        self.modal_error = None;
        self.status_message = format!(
            "Selected {} (BoxRec #{})",
            selected.full_name, selected.boxrec_id
        );
        self.close_boxrec_search();
    }

    pub fn step_input_date_days(&mut self, delta: i64) {
        if delta > 0 {
            for _ in 0..delta {
                if let Some(next) = self.input_date.succ_opt() {
                    self.input_date = next;
                }
            }
        } else if delta < 0 {
            for _ in 0..(-delta) {
                if let Some(prev) = self.input_date.pred_opt() {
                    self.input_date = prev;
                }
            }
        }
    }

    pub fn step_input_date_months(&mut self, delta: i32) {
        let months = Months::new(delta.unsigned_abs());
        let updated = if delta >= 0 {
            self.input_date.checked_add_months(months)
        } else {
            self.input_date.checked_sub_months(months)
        };
        if let Some(d) = updated {
            self.input_date = d;
        }
    }

    pub fn step_input_date_years(&mut self, delta: i32) {
        self.step_input_date_months(delta.saturating_mul(12));
    }

    pub fn reset_input_date_today(&mut self) {
        self.input_date = Local::now().date_naive();
    }

    /// Advances from Fighter 1 to Fighter 2 on `Enter` when Fighter 2 is still empty,
    /// otherwise submits the new match form.
    pub fn handle_new_match_enter(&mut self) {
        if self.form_field == FormField::FighterA {
            if self.input_fighter_a.trim().is_empty() {
                self.modal_error = Some("Enter Fighter 1 name.".to_string());
                return;
            }
            if self.input_fighter_b.trim().is_empty() {
                self.modal_error = None;
                self.form_field = FormField::FighterB;
                return;
            }
        }
        self.submit_new_match();
    }

    /// Opens the BoxRec ID modal for either the active match or selected match.
    pub fn open_boxrec_editor(&mut self) {
        self.confirm_delete_id = None;
        self.modal_error = None;
        let target = match self.screen {
            Screen::Scoring => self.current_match.clone(),
            Screen::Home => self.matches.get(self.selected_match_idx).cloned(),
            _ => None,
        };

        let Some(m) = target else {
            self.status_message = "No match selected.".to_string();
            return;
        };

        self.previous_screen = self.screen;
        self.boxrec_target_match_id = Some(m.id);
        self.boxrec_target_title = m.title();
        self.boxrec_fighter_a_name = m.fighter_a.clone();
        self.boxrec_fighter_b_name = m.fighter_b.clone();
        self.boxrec_side = FighterSide::FighterA;
        self.input_boxrec_a = m.fighter_a_boxrec_id.unwrap_or_default();
        self.input_boxrec_b = m.fighter_b_boxrec_id.unwrap_or_default();
        self.screen = Screen::EditBoxRec;
        self.status_message = "Edit BoxRec IDs".to_string();
    }

    /// Returns the BoxRec profile URL for the currently focused fighter in `EditBoxRec`,
    /// or sets an inline modal error if that fighter has no ID entered yet.
    pub fn active_boxrec_profile_url(&mut self) -> Option<String> {
        let raw = match self.boxrec_side {
            FighterSide::FighterA => self.input_boxrec_a.trim(),
            FighterSide::FighterB => self.input_boxrec_b.trim(),
        };
        if raw.is_empty() {
            self.modal_error = Some("Enter a BoxRec ID first.".to_string());
            None
        } else {
            self.modal_error = None;
            Some(format!("https://boxrec.com/en/box-pro/{}", raw))
        }
    }

    pub fn submit_boxrec_ids(&mut self) {
        let Some(match_id) = self.boxrec_target_match_id else {
            self.screen = self.previous_screen;
            return;
        };

        match self.service.set_boxrec_ids(
            match_id,
            self.input_boxrec_a.clone(),
            self.input_boxrec_b.clone(),
        ) {
            Ok(updated) => {
                if self
                    .current_match
                    .as_ref()
                    .map(|m| m.id == updated.id)
                    .unwrap_or(false)
                {
                    self.current_match = Some(updated.clone());
                }
                self.reload_matches();
                self.spawn_dropbox_sync_if_active();
                self.modal_error = None;
                self.screen = self.previous_screen;
                self.status_message = format!("Saved BoxRec IDs for {}", updated.title());
            }
            Err(e) => {
                let msg = format!("Failed to save BoxRec IDs: {}", e);
                self.modal_error = Some(msg.clone());
                self.status_message = msg;
            }
        }
    }

    /// Opens the Finish / Stoppage modal (TKO, RTD/Towel, KO, DQ, TD, Decision).
    pub fn open_finish_match_modal(&mut self) {
        self.open_finish_match_modal_with(None);
    }

    pub fn open_finish_match_modal_with(&mut self, preset_method: Option<FinishMethod>) {
        self.confirm_delete_id = None;
        self.modal_error = None;
        let target = match self.screen {
            Screen::Scoring => self.current_match.clone(),
            Screen::Home => self.matches.get(self.selected_match_idx).cloned(),
            _ => None,
        };

        let Some(m) = target else {
            self.status_message = "No match selected.".to_string();
            return;
        };

        self.previous_screen = self.screen;
        self.finish_target_match_id = Some(m.id);
        self.finish_target_title = m.title();
        self.finish_fighter_a_name = m.fighter_a.clone();
        self.finish_fighter_b_name = m.fighter_b.clone();
        self.finish_max_rounds = m.scheduled_rounds;
        self.finish_field = FinishField::Method;

        let (tot_a, tot_b) = m.total_scores();
        self.finish_cards_summary = format!(
            "{} - {} ({} {})",
            tot_a,
            tot_b,
            m.locked_rounds.len(),
            if m.locked_rounds.len() == 1 {
                "rd"
            } else {
                "rds"
            }
        );

        if let Some(existing) = &m.outcome {
            self.finish_method = preset_method.unwrap_or(existing.method);
            self.finish_winner = existing.winner;
            self.finish_round = existing.round;
        } else {
            self.finish_method = preset_method.unwrap_or(FinishMethod::Tko);
            self.finish_winner = if tot_b > tot_a {
                Some(FighterSide::FighterB)
            } else {
                Some(FighterSide::FighterA)
            };

            // Determine the current round smartly from the active round, resumed round, or running timer
            let timer_round = if self.screen == Screen::Scoring {
                self.timer.as_ref().and_then(|t| match t.phase {
                    TimerPhase::InRound { round } => Some(round),
                    TimerPhase::InBreak { after_round, .. } => Some(after_round),
                    _ => None,
                })
            } else {
                None
            };

            let current_rnd = match &m.active_round {
                Some(r) if !r.is_walkout() => r.round_number,
                _ => m
                    .resume_round
                    .as_ref()
                    .map(|r| r.round_number)
                    .or(timer_round)
                    .unwrap_or_else(|| ((m.locked_rounds.len() as u8) + 1).min(m.scheduled_rounds)),
            };
            self.finish_round = current_rnd.clamp(1, m.scheduled_rounds);
        }

        self.screen = Screen::FinishMatch;
        self.status_message = "Finish match".to_string();
    }

    pub fn preview_finish_outcome(&self) -> String {
        match self.finish_winner {
            Some(side) => {
                let winner_name = match side {
                    FighterSide::FighterA => fighter_last_name(&self.finish_fighter_a_name),
                    FighterSide::FighterB => fighter_last_name(&self.finish_fighter_b_name),
                };
                if self.finish_method == FinishMethod::Decision {
                    format!("{} ({})", winner_name, self.finish_method.short_label())
                } else {
                    format!(
                        "{} by {} (R{})",
                        winner_name,
                        self.finish_method.short_label(),
                        self.finish_round
                    )
                }
            }
            None => {
                if self.finish_method == FinishMethod::Decision {
                    format!("Draw ({})", self.finish_method.short_label())
                } else {
                    format!(
                        "Draw ({} R{})",
                        self.finish_method.short_label(),
                        self.finish_round
                    )
                }
            }
        }
    }

    pub fn cycle_finish_winner_next(&mut self) {
        self.finish_winner = match self.finish_winner {
            Some(FighterSide::FighterA) => Some(FighterSide::FighterB),
            Some(FighterSide::FighterB) => None,
            None => Some(FighterSide::FighterA),
        };
    }

    pub fn cycle_finish_winner_prev(&mut self) {
        self.finish_winner = match self.finish_winner {
            Some(FighterSide::FighterA) => None,
            Some(FighterSide::FighterB) => Some(FighterSide::FighterA),
            None => Some(FighterSide::FighterB),
        };
    }

    pub fn submit_finish_match(&mut self) {
        let Some(match_id) = self.finish_target_match_id else {
            self.screen = self.previous_screen;
            return;
        };

        let outcome = MatchOutcome {
            method: self.finish_method,
            winner: self.finish_winner,
            round: self.finish_round,
        };

        // If finishing the currently active match in Scoring, apply directly to preserve in-memory state
        if self
            .current_match
            .as_ref()
            .map(|m| m.id == match_id)
            .unwrap_or(false)
        {
            if let Some(ref mut m) = self.current_match {
                m.finish_match(outcome);
            }
            if self.save_current_match() {
                let summary = self
                    .current_match
                    .as_ref()
                    .and_then(|m| m.outcome_summary())
                    .unwrap_or_else(|| "Complete".to_string());
                if let Some(ref mut timer) = self.timer {
                    timer.phase = TimerPhase::Completed;
                    timer.remaining = Duration::ZERO;
                    timer.paused = true;
                    timer.last_prompt = None;
                }
                self.screen = self.previous_screen;
                self.status_message = format!("Result: {}", summary);
            }
            return;
        }

        match self.service.finish_match(match_id, outcome) {
            Ok(updated) => {
                let summary = updated
                    .outcome_summary()
                    .unwrap_or_else(|| "Complete".to_string());
                self.reload_matches();
                self.spawn_dropbox_sync_if_active();
                self.screen = self.previous_screen;
                self.status_message = format!("Result: {}", summary);
            }
            Err(e) => {
                self.status_message = format!("Failed to finish match: {}", e);
            }
        }
    }

    pub fn submit_new_match(&mut self) {
        let a = self.input_fighter_a.trim().to_string();
        let b = self.input_fighter_b.trim().to_string();
        if a.is_empty() {
            self.form_field = FormField::FighterA;
            let msg = "Enter Fighter 1 name.".to_string();
            self.modal_error = Some(msg.clone());
            self.status_message = msg;
            return;
        }
        if b.is_empty() {
            self.form_field = FormField::FighterB;
            let msg = "Enter Fighter 2 name.".to_string();
            self.modal_error = Some(msg.clone());
            self.status_message = msg;
            return;
        }
        let date = self.input_date;

        match self.service.create_match_with_boxrec(
            a,
            b,
            self.input_new_boxrec_a.clone(),
            self.input_new_boxrec_b.clone(),
            date,
            self.input_rounds,
        ) {
            Ok(created) => {
                self.close_boxrec_search();
                self.modal_error = None;
                self.reload_matches();
                self.spawn_dropbox_sync_if_active();
                self.start_scoring_match(created);
            }
            Err(e) => {
                let msg = format!("Failed to save match: {}", e);
                self.modal_error = Some(msg.clone());
                self.status_message = msg;
            }
        }
    }

    pub fn start_scoring_match(&mut self, boxing_match: BoxingMatch) {
        self.confirm_delete_id = None;
        self.scorecard_scroll = None;
        let mut timer = MatchTimer::new(
            boxing_match.scheduled_rounds,
            boxing_match.round_duration_secs,
            boxing_match.break_duration_secs,
        );

        if boxing_match.is_complete() {
            timer.phase = TimerPhase::Completed;
            timer.remaining = Duration::ZERO;
            timer.paused = true;
            timer.last_prompt = None;
            self.status_message.clear();
            self.alert_until = None;
        } else {
            match &boxing_match.active_round {
                Some(active) if active.is_walkout() => {
                    let next_rnd = boxing_match
                        .resume_round
                        .as_ref()
                        .map(|r| r.round_number)
                        .unwrap_or(1);
                    timer.phase = TimerPhase::Ready {
                        next_round: next_rnd,
                    };
                    timer.last_prompt = None;
                    self.status_message = "Walkout — [Enter] Start R1".to_string();
                }
                Some(active) => {
                    timer.sync_to_round(active.round_number);
                    self.status_message.clear();
                }
                None => {
                    timer.phase = TimerPhase::Completed;
                    timer.remaining = Duration::ZERO;
                    timer.paused = true;
                }
            }
            self.alert_until = Some(Instant::now() + Duration::from_secs(2));
        }

        self.current_match = Some(boxing_match);
        self.timer = Some(timer);
        self.screen = Screen::Scoring;
    }

    pub fn deduct_point(&mut self, side: FighterSide) {
        let Some(ref mut m) = self.current_match else {
            return;
        };
        if m.deduct_point(side) {
            let fighter_name = match side {
                FighterSide::FighterA => m.fighter_a.clone(),
                FighterSide::FighterB => m.fighter_b.clone(),
            };
            if self.save_current_match() {
                self.status_message = format!("-1 {}", fighter_name);
            }
        } else if m.is_complete() {
            self.status_message = "Match complete — [U]ndo or [F]inish".to_string();
        }
    }

    pub fn restore_point(&mut self, side: FighterSide) {
        let Some(ref mut m) = self.current_match else {
            return;
        };
        if m.restore_point(side) {
            let fighter_name = match side {
                FighterSide::FighterA => m.fighter_a.clone(),
                FighterSide::FighterB => m.fighter_b.clone(),
            };
            if self.save_current_match() {
                self.status_message = format!("+1 {}", fighter_name);
            }
        } else if !m.is_complete() {
            self.status_message = "Already at 10 pts".to_string();
        }
    }

    pub fn lock_current_round(&mut self) {
        let Some(ref mut m) = self.current_match else {
            return;
        };
        let Some(locked) = m.lock_round() else {
            self.status_message = "Match complete — [U]ndo or [F]inish".to_string();
            return;
        };

        let fighter_a = m.fighter_a.clone();
        let fighter_b = m.fighter_b.clone();
        let next_round_num = m.active_round.as_ref().map(|r| r.round_number);
        let (tot_a, tot_b) = m.total_scores();
        let outcome_summary = m.outcome_summary();

        if !self.save_current_match() {
            return;
        }
        self.scorecard_scroll = None;

        if locked.is_walkout() {
            if let Some(next_rnd) = next_round_num {
                if let Some(ref mut timer) = self.timer {
                    if matches!(timer.phase, TimerPhase::Ready { .. }) {
                        timer.sync_to_round(next_rnd);
                        timer.paused = false;
                    }
                }
                self.alert_until = Some(Instant::now() + Duration::from_secs(3));
                self.status_message = format!(
                    "Walkout {}-{} locked — 🔔 Round {}",
                    locked.fighter_a_score, locked.fighter_b_score, next_rnd
                );
            } else {
                if let Some(ref mut timer) = self.timer {
                    timer.phase = TimerPhase::Completed;
                    timer.remaining = Duration::ZERO;
                    timer.paused = true;
                    timer.last_prompt = None;
                }
                self.status_message = format!(
                    "Walkout {}-{} — {}",
                    locked.fighter_a_score,
                    locked.fighter_b_score,
                    outcome_summary.unwrap_or_else(|| "Complete".to_string())
                );
            }
        } else if let Some(next_rnd) = next_round_num {
            if let Some(ref mut timer) = self.timer {
                // Only start the timer from Ready; never reset an active round or break clock
                if matches!(timer.phase, TimerPhase::Ready { .. }) {
                    timer.sync_to_round(next_rnd);
                }
            }
            self.status_message = format!(
                "R{} locked ({}-{}) — Scoring R{}",
                locked.round_number,
                locked.fighter_a_score,
                locked.fighter_b_score,
                next_rnd
            );
        } else {
            if let Some(ref mut timer) = self.timer {
                timer.phase = TimerPhase::Completed;
                timer.remaining = Duration::ZERO;
                timer.paused = true;
                timer.last_prompt = None;
            }
            self.status_message = format!(
                "Final: {} {} - {} {}",
                fighter_a, tot_a, tot_b, fighter_b
            );
        }
    }

    pub fn undo_last_locked_round(&mut self) {
        let Some(ref mut m) = self.current_match else {
            return;
        };
        if m.undo_last_round() {
            let active_copy = m.active_round.clone();
            let outcome_summary = m.outcome_summary();
            if !self.save_current_match() {
                return;
            }
            self.scorecard_scroll = None;
            if let Some(active) = active_copy {
                if active.is_walkout() {
                    if let Some(ref mut timer) = self.timer {
                        timer.phase = TimerPhase::Ready { next_round: 1 };
                        timer.remaining = timer.round_duration;
                        timer.last_prompt = None;
                    }
                    self.status_message = "Re-opened Walkout".to_string();
                } else {
                    if let Some(ref mut timer) = self.timer {
                        timer.sync_to_round(active.round_number);
                        timer.paused = false;
                    }
                    self.status_message = format!("Re-opened Round {}", active.round_number);
                }
            } else if let Some(summary) = outcome_summary {
                self.status_message = format!("Result: {}", summary);
            }
        } else {
            self.status_message = "Already at Walkout".to_string();
        }
    }

    pub fn open_walkout_stage(&mut self) {
        let Some(ref mut m) = self.current_match else {
            return;
        };
        m.open_walkout();
        let has_locked_or_resumed =
            !m.locked_rounds.is_empty() || m.resume_round.is_some() || m.outcome.is_some();
        if !self.save_current_match() {
            return;
        }
        self.scorecard_scroll = None;
        if !has_locked_or_resumed {
            if let Some(ref mut timer) = self.timer {
                timer.phase = TimerPhase::Ready { next_round: 1 };
                timer.remaining = timer.round_duration;
                timer.last_prompt = None;
            }
        }
        self.status_message = "Walkout — [Enter] Lock".to_string();
    }

    pub fn spawn_release_check(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.release_check_rx = Some(rx);
        thread::spawn(move || {
            let output = Command::new("curl")
                .args([
                    "-sL",
                    "--max-time",
                    "3",
                    "-H",
                    "Accept: application/vnd.github+json",
                    "-H",
                    "User-Agent: boxing-scorecard",
                    LATEST_RELEASE_API_URL,
                ])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output();
            if let Ok(out) = output {
                if out.status.success() {
                    if let Ok(text) = String::from_utf8(out.stdout) {
                        if let Some(tag) = extract_json_tag_name(&text) {
                            let _ = tx.send(tag);
                        }
                    }
                }
            }
        });
    }

    pub fn poll_release_check(&mut self) {
        if let Some(ref rx) = self.release_check_rx {
            if let Ok(tag) = rx.try_recv() {
                self.latest_release_version = Some(tag);
                self.release_check_rx = None;
            }
        }
    }

    pub fn spawn_dropbox_sync_if_active(&mut self) {
        if self.dropbox_sync_disabled_for_test {
            return;
        }
        if self.settings.dropbox.is_active() {
            self.spawn_dropbox_sync();
        }
    }

    pub fn spawn_dropbox_sync(&mut self) {
        if self.dropbox_sync_disabled_for_test {
            self.sync_status = "Disabled (--test)".to_string();
            if self.screen == Screen::Settings {
                self.modal_error = Some("Dropbox sync is disabled in --test mode.".to_string());
            }
            return;
        }
        if !self.settings.dropbox.is_configured() {
            self.sync_status = "Not configured".to_string();
            if self.screen == Screen::Settings {
                self.modal_error = Some("Configure a Dropbox App Key or Token first.".to_string());
            }
            return;
        }
        if self.sync_in_flight {
            self.sync_pending = true;
            return;
        }
        self.modal_error = None;
        self.sync_in_flight = true;
        self.sync_pending = false;
        self.sync_status = "Syncing...".to_string();
        let mut dbx_settings = self.settings.dropbox.clone();
        let local_matches = self.matches.clone();
        let (tx, rx) = mpsc::channel();
        self.dropbox_event_rx = Some(rx);

        thread::spawn(move || {
            let client = DropboxClient::default();
            match client.sync_matches(&mut dbx_settings, &local_matches) {
                Ok(outcome) => {
                    let refreshed_access_token = if outcome.token_refreshed {
                        dbx_settings.access_token.clone()
                    } else {
                        None
                    };
                    let _ = tx.send(DropboxBgEvent::SyncComplete {
                        refreshed_access_token,
                        outcome,
                    });
                }
                Err(e) => {
                    let _ = tx.send(DropboxBgEvent::Error(e.to_string()));
                }
            }
        });
    }

    pub fn spawn_dropbox_oauth_and_sync(&mut self, auth_code: String, code_verifier: String) {
        if self.dropbox_sync_disabled_for_test {
            self.sync_status = "Disabled (--test)".to_string();
            return;
        }
        self.sync_in_flight = true;
        self.sync_pending = false;
        self.sync_status = "Authorizing...".to_string();
        self.status_message = "Connecting to Dropbox...".to_string();
        let mut dbx_settings = self.settings.dropbox.clone();
        let local_matches = self.matches.clone();
        let (tx, rx) = mpsc::channel();
        self.dropbox_event_rx = Some(rx);

        thread::spawn(move || {
            let client = DropboxClient::default();
            match client.exchange_auth_code(&dbx_settings.app_key, &auth_code, &code_verifier) {
                Ok(tokens) => {
                    dbx_settings.access_token = Some(tokens.access_token.clone());
                    if tokens.refresh_token.is_some() {
                        dbx_settings.refresh_token = tokens.refresh_token.clone();
                    }
                    dbx_settings.enabled = true;
                    match client.sync_matches(&mut dbx_settings, &local_matches) {
                        Ok(outcome) => {
                            let _ = tx.send(DropboxBgEvent::OAuthAndSyncComplete {
                                access_token: dbx_settings
                                    .access_token
                                    .unwrap_or(tokens.access_token),
                                refresh_token: dbx_settings.refresh_token,
                                outcome,
                            });
                        }
                        Err(e) => {
                            let _ = tx.send(DropboxBgEvent::Error(e.to_string()));
                        }
                    }
                }
                Err(e) => {
                    let _ = tx.send(DropboxBgEvent::Error(e.to_string()));
                }
            }
        });
    }

    pub fn poll_dropbox_events(&mut self) {
        let recv_res = match self.dropbox_event_rx {
            Some(ref rx) => rx.try_recv(),
            None => return,
        };
        let event = match recv_res {
            Ok(ev) => ev,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.dropbox_event_rx = None;
                self.sync_in_flight = false;
                self.sync_status = "Error: Sync interrupted".to_string();
                return;
            }
        };
        self.dropbox_event_rx = None;
        self.sync_in_flight = false;

        match event {
            DropboxBgEvent::OAuthAndSyncComplete {
                access_token,
                refresh_token,
                outcome,
            } => {
                self.settings.dropbox.access_token = Some(access_token);
                if refresh_token.is_some() {
                    self.settings.dropbox.refresh_token = refresh_token;
                }
                self.settings.dropbox.enabled = true;
                self.save_settings();
                self.apply_sync_outcome(outcome, true);
            }
            DropboxBgEvent::SyncComplete {
                refreshed_access_token,
                outcome,
            } => {
                if let Some(fresh) = refreshed_access_token {
                    self.settings.dropbox.access_token = Some(fresh);
                    self.save_settings();
                }
                self.apply_sync_outcome(outcome, false);
            }
            DropboxBgEvent::Error(err_msg) => {
                self.sync_status = format!("Error: {}", err_msg);
                self.status_message = format!("Dropbox sync error: {}", err_msg);
                self.alert_until = Some(Instant::now() + Duration::from_secs(4));
            }
        }

        if self.sync_pending
            && self.settings.dropbox.is_active()
            && !self.dropbox_sync_disabled_for_test
        {
            self.sync_pending = false;
            self.spawn_dropbox_sync();
        }
    }

    pub fn apply_sync_outcome(&mut self, outcome: SyncOutcome, from_oauth: bool) {
        let mut live_local = self.matches.clone();
        if let Some(ref cur) = self.current_match {
            if let Some(existing) = live_local.iter_mut().find(|m| m.id == cur.id) {
                *existing = cur.clone();
            } else {
                live_local.push(cur.clone());
            }
        }

        let remerged = merge_matches(
            &live_local,
            &outcome.matches,
            &self.settings.dropbox.deleted_match_ids,
        );

        let mut live_sorted = live_local;
        live_sorted.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));

        let mut outcome_sorted = outcome.matches;
        outcome_sorted.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));

        if remerged != live_sorted {
            if let Err(e) = self.service.repository().save_all(&remerged) {
                self.sync_status = format!("Local write error: {}", e);
                self.status_message = format!("Failed to write synced matches: {}", e);
                self.alert_until = Some(Instant::now() + Duration::from_secs(4));
                return;
            }
            self.reload_matches();
            if let Some(ref cur) = self.current_match {
                if let Some(updated_cur) = self.matches.iter().find(|m| m.id == cur.id) {
                    self.current_match = Some(updated_cur.clone());
                }
            }
        }

        if remerged != outcome_sorted {
            // Local edits occurred while sync was in flight; schedule a follow-up push
            self.sync_pending = true;
        }

        self.sync_status = "Synced".to_string();
        if from_oauth {
            self.status_message = format!(
                "Dropbox connected & synced ({} matches)",
                self.matches.len()
            );
            self.alert_until = Some(Instant::now() + Duration::from_secs(4));
        }
    }

    pub fn is_update_available(&self) -> Option<&str> {
        let latest = self.latest_release_version.as_deref()?;
        let current_ver = parse_semver(APP_VERSION)?;
        let latest_ver = parse_semver(latest)?;
        if latest_ver > current_ver {
            Some(latest)
        } else {
            None
        }
    }

    pub fn current_scorecard_row_count(&self) -> usize {
        let Some(ref m) = self.current_match else {
            return 0;
        };
        let has_active_official = m
            .active_round
            .as_ref()
            .map(|r| !r.is_walkout())
            .unwrap_or(false);
        let has_official_rounds = !m.locked_rounds.is_empty() || has_active_official;
        let mut count = 2; // Walkout + blank spacer
        count += m.locked_rounds.len();
        if has_active_official {
            count += 1;
        }
        if has_official_rounds {
            count += 1; // blank spacer after official rounds
        }
        if m.outcome.is_some() {
            count += 2; // Result + blank spacer
        }
        count += 1; // TOTAL
        count
    }

    pub fn scroll_scorecard_up(&mut self, step: usize) {
        let count = self.current_scorecard_row_count();
        if count == 0 {
            return;
        }
        let last = count - 1;
        let current = self.scorecard_scroll.unwrap_or(last).min(last);
        self.scorecard_scroll = Some(current.saturating_sub(step));
    }

    pub fn scroll_scorecard_down(&mut self, step: usize) {
        let count = self.current_scorecard_row_count();
        if count == 0 {
            return;
        }
        let last = count - 1;
        let current = self.scorecard_scroll.unwrap_or(last).min(last);
        let next = (current + step).min(last);
        if next >= last {
            self.scorecard_scroll = None;
        } else {
            self.scorecard_scroll = Some(next);
        }
    }

    pub fn scroll_scorecard_top(&mut self) {
        if self.current_scorecard_row_count() > 0 {
            self.scorecard_scroll = Some(0);
        }
    }

    pub fn scroll_scorecard_bottom(&mut self) {
        self.scorecard_scroll = None;
    }

    pub fn handle_timer_prompt(&mut self, prompt: TimerPrompt) {
        self.alert_until = Some(Instant::now() + Duration::from_secs(4));

        if let TimerPrompt::RoundStarted { round } = prompt {
            let mut last_locked = None;
            loop {
                let should_lock = self
                    .current_match
                    .as_ref()
                    .and_then(|m| m.active_round.as_ref())
                    .map(|active| !active.is_walkout() && active.round_number < round)
                    .unwrap_or(false);
                if !should_lock {
                    break;
                }
                let locked = self
                    .current_match
                    .as_mut()
                    .and_then(|m| m.lock_round());
                if let Some(score) = locked {
                    last_locked = Some(score);
                } else {
                    break;
                }
            }
            if let Some(locked) = last_locked {
                if self.save_current_match() {
                    self.scorecard_scroll = None;
                    self.status_message = format!(
                        "R{} locked ({}-{}) — Round {}",
                        locked.round_number,
                        locked.fighter_a_score,
                        locked.fighter_b_score,
                        round
                    );
                }
            }
        }
    }

    pub fn skip_timer_phase(&mut self) {
        let prompt = self.timer.as_mut().and_then(|t| t.skip_phase());
        if let Some(p) = prompt {
            self.handle_timer_prompt(p);
        }
    }

    pub fn on_tick(&mut self, delta: Duration) {
        self.poll_release_check();
        self.poll_dropbox_events();
        self.poll_boxrec_search_events();
        if self.screen == Screen::Scoring {
            let prompt = self.timer.as_mut().and_then(|t| t.tick(delta));
            if let Some(p) = prompt {
                self.handle_timer_prompt(p);
            }
        }
    }

    pub fn is_alert_active(&self) -> bool {
        self.alert_until
            .map(|until| Instant::now() < until)
            .unwrap_or(false)
    }
}
