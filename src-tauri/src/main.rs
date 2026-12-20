#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth;
mod horizon;
mod minecraft;
mod minecraft_session;
mod settings;

use serde::Serialize;
use tauri::Emitter;

#[derive(Serialize)]
struct LauncherState {
    version: String,
    account_name: Option<String>,
    game_account_name: Option<String>,
    authenticated: bool,
    auth_server_available: bool,
    java_path: Option<String>,
    game_directory: String,
}

#[tauri::command]
async fn get_launcher_state(app: tauri::AppHandle) -> Result<LauncherState, String> {
    let prefs = settings::load(&app)?;
    let (account_name, authenticated, auth_server_available) =
        match auth::verify_saved_session().await {
            Ok(Some(username)) => (Some(username), true, true),
            Ok(None) => (None, false, true),
            Err(auth::AuthError::ServerUnavailable) => (None, false, false),
            Err(auth::AuthError::Storage(error)) => return Err(error),
            Err(auth::AuthError::InvalidCredentials) => (None, false, true),
        };
    let directory = minecraft::game_directory(&app)?;
    let game_account_name = minecraft_session::load_valid_account()?.map(|account| account.name);
    Ok(LauncherState {
        version: "26.3".to_string(),
        account_name,
        game_account_name,
        authenticated,
        auth_server_available,
        java_path: prefs.java_path,
        game_directory: directory.display().to_string(),
    })
}

#[tauri::command]
async fn save_settings(app: tauri::AppHandle, java_path: String) -> Result<(), String> {
    settings::save(
        &app,
        settings::Preferences {
            java_path: if java_path.trim().is_empty() {
                None
            } else {
                Some(java_path.trim().to_string())
            },
        },
    )
}

#[tauri::command]
async fn ali_login(username: String, password: String) -> Result<String, String> {
    match auth::login(username, password).await {
        Ok(username) => Ok(username),
        Err(auth::AuthError::InvalidCredentials) => Err(auth::credentials_message().to_string()),
        Err(auth::AuthError::ServerUnavailable) => Err(auth::unavailable_message().to_string()),
        Err(auth::AuthError::Storage(error)) => Err(error),
    }
}

#[tauri::command]
async fn sign_out(app: tauri::AppHandle) -> Result<bool, String> {
    let server_revoked = auth::logout().await.map_err(|error| match error {
        auth::AuthError::Storage(message) => message,
        auth::AuthError::ServerUnavailable => auth::unavailable_message().to_string(),
        auth::AuthError::InvalidCredentials => auth::credentials_message().to_string(),
    })?;
    app.emit("account-updated", ())
        .map_err(|error| error.to_string())?;
    Ok(server_revoked)
}

#[tauri::command]
async fn launch_game(app: tauri::AppHandle, version: String) -> Result<(), String> {
    let prefs = settings::load(&app)?;
    match auth::verify_saved_session().await {
        Ok(Some(_)) => {}
        Ok(None) => return Err("Önce sunucu hesabınla giriş yap.".to_string()),
        Err(auth::AuthError::ServerUnavailable) => {
            return Err(auth::unavailable_message().to_string())
        }
        Err(auth::AuthError::Storage(error)) => return Err(error),
        Err(auth::AuthError::InvalidCredentials) => {
            return Err("Hesap oturumu geçersiz; yeniden giriş yap.".to_string())
        }
    }
    let account = minecraft_session::load_valid_account()?.ok_or_else(|| {
        "Geçerli ve lisanslı oyun oturumu bulunamadı; oyun güvenli biçimde başlatılamadı."
            .to_string()
    })?;
    Box::pin(horizon::prepare_and_launch(
        app,
        &version,
        prefs.java_path,
        account,
    ))
    .await
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_launcher_state,
            save_settings,
            ali_login,
            sign_out,
            launch_game
        ])
        .run(tauri::generate_context!())
        .expect("error while running Ali Launcher");
}
