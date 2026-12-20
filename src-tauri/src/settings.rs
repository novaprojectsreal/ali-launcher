use serde::{Deserialize, Serialize};
use std::fs;
use tauri::{AppHandle, Manager};

#[derive(Default, Serialize, Deserialize)]
pub struct Preferences {
    pub java_path: Option<String>,
}

fn settings_path(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    let directory = app
        .path()
        .app_config_dir()
        .map_err(|error| error.to_string())?;
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    Ok(directory.join("settings.json"))
}

pub fn load(app: &AppHandle) -> Result<Preferences, String> {
    let path = settings_path(app)?;
    if !path.exists() {
        return Ok(Preferences::default());
    }
    let content = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let preferences: Preferences =
        serde_json::from_str(&content).map_err(|error| format!("Ayarlar okunamadı: {error}"))?;
    if content.contains("\"microsoft_client_id\"") {
        let sanitized =
            serde_json::to_string_pretty(&preferences).map_err(|error| error.to_string())?;
        fs::write(settings_path(app)?, sanitized)
            .map_err(|error| format!("Eski ayarlar temizlenemedi: {error}"))?;
    }
    Ok(preferences)
}

pub fn save(app: &AppHandle, preferences: Preferences) -> Result<(), String> {
    let path = settings_path(app)?;
    let content = serde_json::to_string_pretty(&preferences).map_err(|error| error.to_string())?;
    fs::write(path, content).map_err(|error| error.to_string())
}
