use crate::minecraft::{self, download_file};
use crate::minecraft_session::Account;
use reqwest::Client;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tauri::{path::BaseDirectory, AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const GAME_VERSION: &str = "26.3";
const HORIZON_RUNTIME: &str = "resources/horizon/horizon-windows-x64";

pub async fn prepare_and_launch(
    app: AppHandle,
    version: &str,
    java_path: Option<String>,
    account: Account,
) -> Result<(), String> {
    if version != GAME_VERSION {
        return Err(format!(
            "Horizon istemcisi Minecraft {GAME_VERSION} içindir."
        ));
    }

    let runtime = runtime_directory(&app)?;
    let game_dir = minecraft::game_directory(&app)?;
    let app_data = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    let horizon_root = app_data.join("horizon");
    let prepared = horizon_root
        .join(".local")
        .join("horizon-client")
        .join(GAME_VERSION);
    fs::create_dir_all(&horizon_root).map_err(|error| error.to_string())?;
    fs::copy(
        runtime.join("research-lock.json"),
        horizon_root.join("research-lock.json"),
    )
    .map_err(|error| format!("Horizon sürüm bilgisi hazırlanamadı: {error}"))?;

    let client = Client::builder()
        .https_only(true)
        .user_agent("Ali-Launcher/0.1.0")
        .build()
        .map_err(|error| error.to_string())?;
    let metadata = minecraft::fetch_version_metadata(&client, GAME_VERSION).await?;
    app.emit(
        "install-progress",
        "Minecraft 26.3 resmi dosyaları hazırlanıyor…",
    )
    .map_err(|error| error.to_string())?;
    minecraft::install_files(&app, &client, &game_dir, GAME_VERSION, &metadata).await?;

    let server = &metadata["downloads"]["server"];
    let server_url = server["url"]
        .as_str()
        .ok_or("Minecraft 26.3 resmi sunucu dosyası bulunamadı.")?;
    let server_jar = game_dir
        .join("versions")
        .join(GAME_VERSION)
        .join(format!("{GAME_VERSION}-server.jar"));
    download_file(&client, server_url, &server_jar, server["sha1"].as_str()).await?;

    prepare_resources(
        &app,
        &runtime,
        &horizon_root,
        &prepared,
        &game_dir,
        &server_jar,
        java_path.as_deref(),
    )
    .await?;
    launch_client(
        &app,
        &runtime.join("horizon-client.exe"),
        &prepared,
        &game_dir,
        &app_data.join("horizon-home"),
        &account,
    )
    .await
}

fn runtime_directory(app: &AppHandle) -> Result<PathBuf, String> {
    let bundled = app
        .path()
        .resolve(HORIZON_RUNTIME, BaseDirectory::Resource)
        .map_err(|error| error.to_string())?;
    if bundled.join("horizon-client.exe").is_file() && bundled.join("horizon-prepare.exe").is_file()
    {
        return Ok(bundled);
    }

    #[cfg(debug_assertions)]
    {
        let development = Path::new(env!("CARGO_MANIFEST_DIR")).join(HORIZON_RUNTIME);
        if development.join("horizon-client.exe").is_file()
            && development.join("horizon-prepare.exe").is_file()
        {
            return Ok(development);
        }
    }

    Err("Horizon 26.3 dosyaları kurulumda bulunamadı.".to_string())
}

async fn prepare_resources(
    app: &AppHandle,
    runtime: &Path,
    horizon_root: &Path,
    prepared: &Path,
    game_dir: &Path,
    server_jar: &Path,
    java_path: Option<&str>,
) -> Result<(), String> {
    let preparer = runtime.join("horizon-prepare.exe");
    let check = tokio::process::Command::new(&preparer)
        .args(["--check", "--root"])
        .arg(horizon_root)
        .arg("--output")
        .arg(prepared)
        .current_dir(runtime)
        .output()
        .await
        .map_err(|error| format!("Horizon kaynak denetimi başlatılamadı: {error}"))?;
    if check.status.success() {
        return Ok(());
    }
    if check.status.code() != Some(1) {
        return Err(format!(
            "Horizon kaynakları denetlenemedi: {}",
            String::from_utf8_lossy(&check.stderr).trim()
        ));
    }

    app.emit(
        "install-progress",
        "Horizon Rust oyun kaynakları hazırlanıyor…",
    )
    .map_err(|error| error.to_string())?;
    let mut command = tokio::process::Command::new(preparer);
    command
        .args(["--prepare", "--complete", "--progress", "json", "--root"])
        .arg(horizon_root)
        .arg("--output")
        .arg(prepared)
        .arg("--minecraft-dir")
        .arg(game_dir)
        .arg("--server-jar")
        .arg(server_jar)
        .current_dir(runtime)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(java_path) = java_path {
        command.arg("--java-home").arg(java_home(java_path)?);
    }

    let mut child = command
        .spawn()
        .map_err(|error| format!("Horizon kaynak hazırlayıcısı başlatılamadı: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or("Horizon hazırlayıcısının çıktı kanalı açılamadı.")?;
    let stderr = child
        .stderr
        .take()
        .ok_or("Horizon hazırlayıcısının hata kanalı açılamadı.")?;

    let app_handle = app.clone();
    let stdout_task = tauri::async_runtime::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Ok(event) = serde_json::from_str::<Value>(&line) {
                if let Some(message) = event["message"].as_str() {
                    let _ = app_handle.emit("install-progress", message);
                } else if let Some(fraction) = event["fraction"].as_f64() {
                    let percent = (fraction.clamp(0.0, 1.0) * 100.0).round() as u8;
                    let _ = app_handle.emit(
                        "install-progress",
                        format!("Horizon kaynakları hazırlanıyor: {percent}%"),
                    );
                } else if let Some(error) = event["error"].as_str() {
                    let _ = app_handle.emit("launcher-error", error);
                }
            }
        }
    });
    let stderr_task = tauri::async_runtime::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        let mut tail = Vec::with_capacity(8);
        while let Ok(Some(line)) = lines.next_line().await {
            if tail.len() == 8 {
                tail.remove(0);
            }
            tail.push(line);
        }
        tail.join("\n")
    });

    let status = child
        .wait()
        .await
        .map_err(|error| format!("Horizon kaynak hazırlayıcısı izlenemedi: {error}"))?;
    stdout_task
        .await
        .map_err(|error| format!("Horizon ilerleme çıktısı okunamadı: {error}"))?;
    let stderr = stderr_task
        .await
        .map_err(|error| format!("Horizon hata çıktısı okunamadı: {error}"))?;
    if !status.success() {
        return Err(if stderr.is_empty() {
            format!("Horizon kaynakları hazırlanamadı ({}).", status)
        } else {
            format!("Horizon kaynakları hazırlanamadı:\n{stderr}")
        });
    }

    let verified = tokio::process::Command::new(runtime.join("horizon-prepare.exe"))
        .args(["--check", "--root"])
        .arg(horizon_root)
        .arg("--output")
        .arg(prepared)
        .current_dir(runtime)
        .status()
        .await
        .map_err(|error| format!("Horizon kaynakları doğrulanamadı: {error}"))?;
    if !verified.success() {
        return Err("Horizon kaynak hazırlama tamamlandı ancak doğrulama başarısız.".to_string());
    }
    Ok(())
}

fn java_home(java_path: &str) -> Result<PathBuf, String> {
    let path = Path::new(java_path);
    if path.is_dir() {
        return Ok(path.to_path_buf());
    }
    if !path.is_file() {
        return Err("Ayarlar içindeki Java dosyası bulunamadı.".to_string());
    }
    path.parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .ok_or_else(|| "Java ana dizini belirlenemedi.".to_string())
}

async fn launch_client(
    app: &AppHandle,
    executable: &Path,
    resources: &Path,
    game_dir: &Path,
    home: &Path,
    account: &Account,
) -> Result<(), String> {
    fs::create_dir_all(home).map_err(|error| error.to_string())?;
    let session = session_payload(account)?;
    let mut child = tokio::process::Command::new(executable)
        .arg("--resources")
        .arg(resources)
        .arg("--game-dir")
        .arg(game_dir)
        .arg("--home")
        .arg(home)
        .arg("--session-stdin")
        .current_dir(game_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Horizon 26.3 başlatılamadı: {error}"))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or("Horizon oturum kanalı açılamadı.")?;
    if let Err(error) = stdin.write_all(&session).await {
        let _ = child.kill().await;
        return Err(format!(
            "Güvenli oyun oturumu Horizon'a aktarılamadı: {error}"
        ));
    }
    drop(stdin);

    app.emit("game-launched", "Horizon 26.3")
        .map_err(|error| error.to_string())?;
    let stderr = child
        .stderr
        .take()
        .ok_or("Horizon hata kanalı açılamadı.")?;
    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let stderr_task = tauri::async_runtime::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            let mut tail = Vec::with_capacity(8);
            while let Ok(Some(line)) = lines.next_line().await {
                if tail.len() == 8 {
                    tail.remove(0);
                }
                tail.push(line);
            }
            tail.join("\n")
        });
        match child.wait().await {
            Ok(status) if status.success() => {
                let _ = app_handle.emit("game-exited", ());
            }
            Ok(status) => {
                let detail = stderr_task.await.unwrap_or_default();
                let message = if detail.is_empty() {
                    format!("Horizon 26.3 koduyla kapandı: {status}.")
                } else {
                    format!("Horizon 26.3 kapandı:\n{detail}")
                };
                let _ = app_handle.emit("launcher-error", message);
                let _ = app_handle.emit("game-exited", ());
            }
            Err(error) => {
                let _ = app_handle.emit(
                    "launcher-error",
                    format!("Horizon işlemi izlenemedi: {error}"),
                );
                let _ = app_handle.emit("game-exited", ());
            }
        }
    });
    Ok(())
}

fn session_payload(account: &Account) -> Result<Vec<u8>, String> {
    let mut session = json!({
        "name": account.name,
        "uuid": account.id_without_dashes(),
        "access_token": account.access_token(),
        "user_type": "msa"
    });
    if !account.xuid().is_empty() {
        session["xuid"] = json!(account.xuid());
    }
    serde_json::to_vec(&session).map_err(|error| error.to_string())
}
