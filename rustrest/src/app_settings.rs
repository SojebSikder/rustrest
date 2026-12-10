use crate::http_client::ProxyConfig;
use crate::theme::{ThemeOverrides, ThemeSelection};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedSettings {
    /// `"Name"` or `{ "mode": "system", "light": "..", "dark": ".." }`.
    #[serde(default)]
    pub theme: ThemeSelection,
    /// theme name -> Zed style keys patched onto that theme.
    #[serde(default, skip_serializing_if = "ThemeOverrides::is_empty")]
    pub theme_overrides: ThemeOverrides,
    #[serde(default = "default_true")]
    pub close_on_outside_click: bool,
    #[serde(default)]
    pub show_form_data_content_type: bool,
    #[serde(default)]
    pub proxy: ProxyConfig,
    /// off lets requests reach sites with self-signed/invalid certificates
    #[serde(default = "default_true")]
    pub ssl_verification: bool,
    /// download and install new releases in the background, then restart
    #[serde(default = "default_true")]
    pub auto_update: bool,
}

fn default_true() -> bool {
    true
}

impl Default for PersistedSettings {
    fn default() -> Self {
        Self {
            theme: ThemeSelection::default(),
            theme_overrides: ThemeOverrides::default(),
            close_on_outside_click: true,
            show_form_data_content_type: false,
            proxy: ProxyConfig::default(),
            ssl_verification: true,
            auto_update: true,
        }
    }
}

pub fn settings_path() -> Option<PathBuf> {
    let dir = dirs::data_dir()?.join(crate::APP_NAME);
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("settings.json"))
}

pub fn save(settings: &PersistedSettings) {
    if let Some(path) = settings_path() {
        if let Ok(json) = serde_json::to_string_pretty(settings) {
            let _ = std::fs::write(path, json);
        }
    }
}

pub fn load() -> PersistedSettings {
    settings_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|content| serde_json::from_str(&content).ok())
        .unwrap_or_default()
}

/// like `load`, but `None` if settings.json is missing or doesn't parse,
/// for reloading after an external edit, where a half-typed file shouldn't be
/// mistaken for "reset everything to defaults".
pub fn try_load() -> Option<PersistedSettings> {
    let content = std::fs::read_to_string(settings_path()?).ok()?;
    serde_json::from_str(&content).ok()
}
