use crate::storage::StorageError;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub const DEFAULT_DROPBOX_REMOTE_PATH: &str = "/matches.json";

fn default_remote_path() -> String {
    DEFAULT_DROPBOX_REMOTE_PATH.to_string()
}

/// Dropbox synchronization settings persisted in `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DropboxSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(default = "default_remote_path")]
    pub remote_path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deleted_match_ids: Vec<Uuid>,
}

impl Default for DropboxSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            app_key: String::new(),
            access_token: None,
            refresh_token: None,
            remote_path: default_remote_path(),
            deleted_match_ids: Vec::new(),
        }
    }
}

impl DropboxSettings {
    /// Returns true if enough credentials are present to authenticate against the Dropbox API.
    pub fn is_configured(&self) -> bool {
        let has_access = self
            .access_token
            .as_ref()
            .map(|t| !t.trim().is_empty())
            .unwrap_or(false);
        let has_refresh = self
            .refresh_token
            .as_ref()
            .map(|t| !t.trim().is_empty())
            .unwrap_or(false)
            && !self.app_key.trim().is_empty();
        has_access || has_refresh
    }

    /// Returns true if Dropbox sync is both enabled and has valid credentials.
    pub fn is_active(&self) -> bool {
        self.enabled && self.is_configured()
    }

    /// Normalizes the remote Dropbox path so it always starts with `/`.
    pub fn normalized_remote_path(&self) -> String {
        let trimmed = self.remote_path.trim();
        if trimmed.is_empty() {
            DEFAULT_DROPBOX_REMOTE_PATH.to_string()
        } else if trimmed.starts_with('/') {
            trimmed.to_string()
        } else {
            format!("/{}", trimmed)
        }
    }

    /// Records a deleted match ID so multi-device merge does not resurrect it from remote.
    pub fn record_deleted_match(&mut self, id: Uuid) {
        if !self.deleted_match_ids.contains(&id) {
            self.deleted_match_ids.push(id);
        }
    }
}

/// Top-level application settings persisted in `settings.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub dropbox: DropboxSettings,
    #[serde(default)]
    pub welcome_dismissed: bool,
}

/// JSON file repository for persisting `AppSettings`.
#[derive(Debug, Clone)]
pub struct JsonSettingsRepository {
    file_path: PathBuf,
}

/// Writes bytes to `path` with owner-only (`0600`) permissions on Unix systems.
pub(crate) fn write_private_file(path: &Path, data: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        file.write_all(data)?;
        file.sync_all()?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        fs::write(path, data)
    }
}

impl JsonSettingsRepository {
    pub fn new(file_path: impl Into<PathBuf>) -> Self {
        Self {
            file_path: file_path.into(),
        }
    }

    /// Derives a `settings.json` path in the same directory as the given matches file.
    pub fn for_matches_path(matches_path: &Path) -> Self {
        let parent = matches_path.parent().unwrap_or_else(|| Path::new(""));
        let path = if parent.as_os_str().is_empty() {
            PathBuf::from("settings.json")
        } else {
            parent.join("settings.json")
        };
        Self::new(path)
    }

    pub fn file_path(&self) -> &Path {
        &self.file_path
    }

    pub fn load(&self) -> Result<AppSettings, StorageError> {
        if !self.file_path.exists() {
            return Ok(AppSettings::default());
        }
        let content = fs::read_to_string(&self.file_path)?;
        if content.trim().is_empty() {
            return Ok(AppSettings::default());
        }
        let settings: AppSettings = serde_json::from_str(&content)?;
        Ok(settings)
    }

    pub fn save(&self, settings: &AppSettings) -> Result<(), StorageError> {
        if let Some(parent) = self.file_path.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                fs::create_dir_all(parent)?;
            }
        }
        let json = serde_json::to_string_pretty(settings)?;
        let mut tmp_os = self.file_path.as_os_str().to_os_string();
        tmp_os.push(".tmp");
        let tmp_path = PathBuf::from(tmp_os);
        write_private_file(&tmp_path, json.as_bytes())?;
        fs::rename(&tmp_path, &self.file_path)?;
        Ok(())
    }
}
