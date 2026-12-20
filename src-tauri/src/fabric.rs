use crate::minecraft::{self, allowed_for_windows, download_file, safe_join};
use crate::minecraft_session::Account;
use reqwest::Client;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use zip::ZipArchive;

const GAME_VERSION: &str = "1.21.11";
const FABRIC_META: &str = "https://meta.fabricmc.net/v2";
pub async fn prepare_and_launch(
    app: AppHandle,
    version: &str,
    java_path: Option<String>,
    account: Account,
) -> Result<(), String> {
    if version != GAME_VERSION {
        return Err(format!("Fabric profili Minecraft {GAME_VERSION} içindir."));
    }

    let root = minecraft::game_directory(&app)?;
    let client = Client::builder()
        .https_only(true)
        .user_agent("Ali-Launcher/0.1.0")
        .build()
        .map_err(|error| error.to_string())?;
    let loader_version = latest_stable_loader(&client).await?;
    let version_metadata = minecraft::fetch_version_metadata(&client, version).await?;

    app.emit(
        "install-progress",
        "Minecraft 1.21.11 dosyaları hazırlanıyor…",
    )
    .map_err(|error| error.to_string())?;
    minecraft::install_files(&app, &client, &root, version, &version_metadata).await?;

    app.emit("install-progress", "Fabric Loader indiriliyor…")
        .map_err(|error| error.to_string())?;
    let profile = fetch_fabric_profile(&client, version, &loader_version).await?;
    let profile_id = profile["id"]
        .as_str()
        .ok_or("Fabric profil kimliği eksik.")?
        .to_string();
    let profile_path = root
        .join("versions")
        .join(&profile_id)
        .join(format!("{profile_id}.json"));
    fs::create_dir_all(
        profile_path
            .parent()
            .ok_or("Fabric profil yolu geçersiz.")?,
    )
    .map_err(|error| error.to_string())?;
    fs::write(
        &profile_path,
        serde_json::to_vec_pretty(&profile).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;

    let mut classpath = Vec::new();
    install_fabric_libraries(&client, &root, &profile, &mut classpath).await?;
    append_minecraft_libraries(&root, &version_metadata, &mut classpath)?;
    classpath.push(
        root.join("versions")
            .join(version)
            .join(format!("{version}.jar")),
    );
    let mut seen = HashSet::new();
    classpath.retain(|entry| seen.insert(entry.clone()));
    if classpath.iter().any(|entry| !entry.is_file()) {
        return Err(
            "Fabric kitaplıklarından biri eksik; indirme işlemi tamamlanamadı.".to_string(),
        );
    }

    let natives_dir = root.join("versions").join(&profile_id).join("natives");
    fs::create_dir_all(&natives_dir).map_err(|error| error.to_string())?;
    extract_windows_natives(&root, &version_metadata, &natives_dir)?;
    fs::create_dir_all(root.join("mods")).map_err(|error| error.to_string())?;
    fs::create_dir_all(root.join("resourcepacks")).map_err(|error| error.to_string())?;

    let java = resolve_java(java_path.as_deref())?;
    verify_java_version(&java).await?;
    let args = create_launch_arguments(
        &version_metadata,
        &profile,
        &root,
        &profile_id,
        &natives_dir,
        &classpath,
        &account,
    )?;
    launch_java(&app, &java, &root, &args).await
}

async fn latest_stable_loader(client: &Client) -> Result<String, String> {
    let versions: Value = client
        .get(format!("{FABRIC_META}/versions/loader/{GAME_VERSION}"))
        .send()
        .await
        .map_err(|error| format!("Fabric sürümleri alınamadı: {error}"))?
        .error_for_status()
        .map_err(|error| format!("Fabric sürümleri alınamadı: {error}"))?
        .json()
        .await
        .map_err(|error| format!("Fabric sürüm yanıtı okunamadı: {error}"))?;
    let versions = versions.as_array().ok_or("Fabric sürüm yanıtı geçersiz.")?;
    versions
        .iter()
        .find(|entry| entry["loader"]["stable"].as_bool() == Some(true))
        .or_else(|| versions.first())
        .and_then(|entry| entry["loader"]["version"].as_str())
        .map(str::to_string)
        .ok_or_else(|| format!("Minecraft {GAME_VERSION} için Fabric Loader bulunamadı."))
}

async fn fetch_fabric_profile(
    client: &Client,
    game_version: &str,
    loader_version: &str,
) -> Result<Value, String> {
    let url = format!("{FABRIC_META}/versions/loader/{game_version}/{loader_version}/profile/json");
    let profile: Value = client
        .get(url)
        .send()
        .await
        .map_err(|error| format!("Fabric profili indirilemedi: {error}"))?
        .error_for_status()
        .map_err(|error| format!("Fabric profili alınamadı: {error}"))?
        .json()
        .await
        .map_err(|error| format!("Fabric profili okunamadı: {error}"))?;
    if profile["inheritsFrom"].as_str() != Some(game_version)
        || profile["mainClass"].as_str().is_none()
    {
        return Err("Fabric profili Minecraft sürümüyle eşleşmiyor.".to_string());
    }
    Ok(profile)
}

async fn install_fabric_libraries(
    client: &Client,
    root: &Path,
    profile: &Value,
    classpath: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let libraries = profile["libraries"]
        .as_array()
        .ok_or("Fabric kitaplık listesi eksik.")?;
    for library in libraries {
        let name = library["name"]
            .as_str()
            .ok_or("Fabric kitaplık adı eksik.")?;
        let relative = maven_path(name)?;
        let path = safe_join(&root.join("libraries"), &relative)?;
        let repository = library["url"]
            .as_str()
            .unwrap_or("https://maven.fabricmc.net/");
        let url = format!("{}/{}", repository.trim_end_matches('/'), relative);
        let sha1 = match library["sha1"].as_str() {
            Some(sha1) if is_sha1(sha1) => sha1.to_string(),
            Some(_) => return Err(format!("Fabric kitaplığında SHA-1 geçersiz: {name}")),
            None => fetch_maven_sha1(client, &url).await?,
        };
        download_file(client, &url, &path, Some(&sha1)).await?;
        classpath.push(path);
    }
    Ok(())
}

async fn fetch_maven_sha1(client: &Client, artifact_url: &str) -> Result<String, String> {
    let response = client
        .get(format!("{artifact_url}.sha1"))
        .send()
        .await
        .map_err(|error| format!("Fabric kitaplık checksum'u alınamadı: {error}"))?
        .error_for_status()
        .map_err(|error| format!("Fabric kitaplık checksum'u alınamadı: {error}"))?;
    let checksum = response
        .text()
        .await
        .map_err(|error| format!("Fabric kitaplık checksum'u okunamadı: {error}"))?;
    let checksum = checksum.trim();
    if !is_sha1(checksum) {
        return Err("Fabric kitaplık checksum biçimi geçersiz.".to_string());
    }
    Ok(checksum.to_ascii_lowercase())
}

fn is_sha1(checksum: &str) -> bool {
    checksum.len() == 40 && checksum.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn append_minecraft_libraries(
    root: &Path,
    metadata: &Value,
    classpath: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let libraries = metadata["libraries"]
        .as_array()
        .ok_or("Minecraft kitaplıkları eksik.")?;
    for library in libraries {
        if !allowed_for_windows(library.get("rules")) {
            continue;
        }
        let artifact = &library["downloads"]["artifact"];
        if let Some(path) = artifact["path"].as_str() {
            classpath.push(safe_join(&root.join("libraries"), path)?);
        }
    }
    Ok(())
}

fn maven_path(coordinate: &str) -> Result<String, String> {
    let coordinate = coordinate.strip_suffix("@jar").unwrap_or(coordinate);
    let mut parts = coordinate.split(':');
    let group = parts.next().unwrap_or_default();
    let artifact = parts.next().unwrap_or_default();
    let version = parts.next().unwrap_or_default();
    if parts.next().is_some()
        || [group, artifact, version].iter().any(|part| {
            part.is_empty()
                || part.contains('/')
                || part.contains('\\')
                || *part == "."
                || *part == ".."
        })
    {
        return Err(format!("Fabric kitaplık tanımı geçersiz: {coordinate}"));
    }
    Ok(format!(
        "{}/{}/{}/{}-{}.jar",
        group.replace('.', "/"),
        artifact,
        version,
        artifact,
        version
    ))
}

fn extract_windows_natives(root: &Path, metadata: &Value, output: &Path) -> Result<(), String> {
    let libraries = metadata["libraries"]
        .as_array()
        .ok_or("Minecraft kitaplıkları eksik.")?;
    for library in libraries {
        if !allowed_for_windows(library.get("rules")) {
            continue;
        }
        let classifier = match library["natives"]["windows"].as_str() {
            Some(classifier) => classifier.replace(
                "${arch}",
                if cfg!(target_pointer_width = "64") {
                    "64"
                } else {
                    "32"
                },
            ),
            None => continue,
        };
        let native = &library["downloads"]["classifiers"][classifier];
        let relative = match native["path"].as_str() {
            Some(path) => path,
            None => continue,
        };
        let archive_path = safe_join(&root.join("libraries"), relative)?;
        if !archive_path.is_file() {
            return Err(format!("Minecraft yerel kitaplığı bulunamadı: {relative}"));
        }
        let file = File::open(archive_path).map_err(|error| error.to_string())?;
        let mut archive = ZipArchive::new(file)
            .map_err(|error| format!("Minecraft yerel kitaplığı açılamadı: {error}"))?;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).map_err(|error| error.to_string())?;
            if entry.is_dir() || entry.name().starts_with("META-INF/") {
                continue;
            }
            let relative = entry
                .enclosed_name()
                .ok_or("Minecraft native arşivinde güvenli olmayan dosya yolu.")?;
            let destination = output.join(relative);
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            let mut output_file = File::create(destination).map_err(|error| error.to_string())?;
            io::copy(&mut entry, &mut output_file).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn create_launch_arguments(
    vanilla: &Value,
    fabric: &Value,
    root: &Path,
    profile_id: &str,
    natives: &Path,
    classpath: &[PathBuf],
    account: &Account,
) -> Result<Vec<String>, String> {
    let classpath = std::env::join_paths(classpath)
        .map_err(|error| format!("Java classpath oluşturulamadı: {error}"))?
        .to_string_lossy()
        .to_string();
    let values = BTreeMap::from([
        ("auth_player_name", account.name.clone()),
        ("version_name", profile_id.to_string()),
        ("game_directory", root.display().to_string()),
        ("assets_root", root.join("assets").display().to_string()),
        (
            "assets_index_name",
            vanilla["assetIndex"]["id"]
                .as_str()
                .ok_or("Minecraft asset indeksi eksik.")?
                .to_string(),
        ),
        ("auth_uuid", account.id_without_dashes()),
        ("auth_access_token", account.access_token().to_string()),
        ("clientid", String::new()),
        ("auth_xuid", account.xuid().to_string()),
        ("version_type", "Ali Fabric".to_string()),
        ("natives_directory", natives.display().to_string()),
        ("launcher_name", "Ali Launcher".to_string()),
        ("launcher_version", "0.1.0".to_string()),
        ("classpath", classpath),
        ("user_properties", "{}".to_string()),
        ("resolution_width", "1280".to_string()),
        ("resolution_height", "720".to_string()),
        ("quickPlayPath", String::new()),
        ("quickPlaySingleplayer", String::new()),
        ("quickPlayRealms", String::new()),
        ("quickPlayMultiplayer", String::new()),
    ]);
    let features = BTreeMap::from([
        ("is_demo_user", false),
        ("has_custom_resolution", true),
        ("has_quick_plays_support", false),
        ("is_quick_play_singleplayer", false),
        ("is_quick_play_multiplayer", false),
        ("is_quick_play_realms", false),
    ]);

    let mut args = Vec::new();
    append_argument_list(
        &mut args,
        vanilla["arguments"]["jvm"]
            .as_array()
            .ok_or("Minecraft JVM argümanları eksik.")?,
        &values,
        &features,
    )?;
    append_argument_list(
        &mut args,
        fabric["arguments"]["jvm"]
            .as_array()
            .ok_or("Fabric JVM argümanları eksik.")?,
        &values,
        &features,
    )?;
    args.push(
        fabric["mainClass"]
            .as_str()
            .ok_or("Fabric başlatma sınıfı eksik.")?
            .to_string(),
    );
    append_argument_list(
        &mut args,
        vanilla["arguments"]["game"]
            .as_array()
            .ok_or("Minecraft oyun argümanları eksik.")?,
        &values,
        &features,
    )?;
    Ok(args)
}

fn append_argument_list(
    target: &mut Vec<String>,
    arguments: &[Value],
    values: &BTreeMap<&str, String>,
    features: &BTreeMap<&str, bool>,
) -> Result<(), String> {
    for argument in arguments {
        let (value, allowed) = if argument.is_object() {
            (
                &argument["value"],
                evaluate_rules(&argument["rules"], features),
            )
        } else {
            (argument, true)
        };
        if !allowed {
            continue;
        }
        match value {
            Value::String(value) => target.push(substitute(value, values)?),
            Value::Array(values_array) => {
                for value in values_array {
                    let value = value.as_str().ok_or("Minecraft argüman biçimi geçersiz.")?;
                    target.push(substitute(value, values)?);
                }
            }
            _ => return Err("Minecraft argüman biçimi geçersiz.".to_string()),
        }
    }
    Ok(())
}

fn evaluate_rules(rules: &Value, features: &BTreeMap<&str, bool>) -> bool {
    let Some(rules) = rules.as_array() else {
        return true;
    };
    let mut allowed = false;
    for rule in rules {
        if rule["os"]["name"]
            .as_str()
            .is_some_and(|name| name != "windows")
        {
            continue;
        }
        if let Some(arch) = rule["os"]["arch"].as_str() {
            let matches = if cfg!(target_pointer_width = "64") {
                arch == "x86_64" || arch == "amd64"
            } else {
                arch == "x86"
            };
            if !matches {
                continue;
            }
        }
        let mut feature_match = true;
        if let Some(expected) = rule["features"].as_object() {
            for (name, value) in expected {
                if features.get(name.as_str()).copied() != value.as_bool() {
                    feature_match = false;
                    break;
                }
            }
        }
        if feature_match {
            allowed = rule["action"].as_str() == Some("allow");
        }
    }
    allowed
}

fn substitute(argument: &str, values: &BTreeMap<&str, String>) -> Result<String, String> {
    let mut result = argument.to_string();
    let mut cursor = 0;
    while let Some(open_offset) = result[cursor..].find("${") {
        let open = cursor + open_offset;
        let close = result[open..]
            .find('}')
            .map(|offset| open + offset)
            .ok_or("Minecraft argümanında kapatılmamış yer tutucu.")?;
        let key = &result[open + 2..close];
        let replacement = values
            .get(key)
            .ok_or_else(|| format!("Minecraft argüman yer tutucusu desteklenmiyor: {key}"))?;
        result.replace_range(open..=close, replacement);
        cursor = open + replacement.len();
    }
    Ok(result)
}

fn resolve_java(configured_path: Option<&str>) -> Result<PathBuf, String> {
    if let Some(configured) = configured_path.filter(|value| !value.trim().is_empty()) {
        let configured = PathBuf::from(configured);
        let candidate = if configured.is_dir() {
            configured.join("bin").join("java.exe")
        } else {
            configured
        };
        if candidate.is_file() {
            return Ok(candidate);
        }
        return Err(format!(
            "Java çalıştırılabilir dosyası bulunamadı: {}",
            candidate.display()
        ));
    }
    Ok(PathBuf::from("java.exe"))
}

async fn verify_java_version(java: &Path) -> Result<(), String> {
    let output = tokio::process::Command::new(java)
        .arg("-version")
        .output()
        .await
        .map_err(|error| format!("Java başlatılamadı: {error}"))?;
    if !output.status.success() {
        return Err("Java sürümü okunamadı.".to_string());
    }
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let version = text
        .lines()
        .find_map(|line| {
            let quote = line.find('"')?;
            let remainder = &line[quote + 1..];
            let end = remainder.find('"')?;
            remainder[..end].split('.').next()?.parse::<u32>().ok()
        })
        .ok_or("Java sürümü anlaşılamadı; Java 21 veya üzeri gereklidir.")?;
    if version < 21 {
        return Err(format!(
            "Minecraft 1.21.11 için Java 21 veya üzeri gerekir (bulunan: {version})."
        ));
    }
    Ok(())
}

async fn launch_java(
    app: &AppHandle,
    java: &Path,
    game_dir: &Path,
    args: &[String],
) -> Result<(), String> {
    let mut child = tokio::process::Command::new(java)
        .args(args)
        .current_dir(game_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Minecraft Fabric başlatılamadı: {error}"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "Minecraft hata kanalı açılamadı.".to_string())?;
    app.emit("game-launched", "Ali Launcher")
        .map_err(|error| error.to_string())?;
    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        let mut tail = Vec::with_capacity(8);
        while let Ok(Some(line)) = lines.next_line().await {
            if tail.len() == 8 {
                tail.remove(0);
            }
            tail.push(line);
        }
        match child.wait().await {
            Ok(status) if status.success() => {
                let _ = app_handle.emit("game-exited", ());
            }
            Ok(status) => {
                let detail = tail.join("\n");
                let message = if detail.is_empty() {
                    format!("Minecraft Fabric {} koduyla kapandı.", status)
                } else {
                    format!("Minecraft Fabric kapandı:\n{detail}")
                };
                let _ = app_handle.emit("launcher-error", message);
                let _ = app_handle.emit("game-exited", ());
            }
            Err(error) => {
                let _ = app_handle.emit(
                    "launcher-error",
                    format!("Minecraft Fabric işlemi izlenemedi: {error}"),
                );
                let _ = app_handle.emit("game-exited", ());
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{append_argument_list, evaluate_rules, is_sha1, maven_path, substitute};
    use serde_json::json;
    use std::collections::BTreeMap;

    #[test]
    fn fabric_maven_coordinates_map_to_safe_artifact_paths() {
        assert_eq!(
            maven_path("net.fabricmc:fabric-loader:0.20.1").unwrap(),
            "net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar"
        );
        assert!(maven_path("../bad:artifact:1").is_err());
        assert!(is_sha1("f1e2033afc8b637150c223b2bfd352d37544bc96"));
        assert!(!is_sha1("not-a-hash"));
    }

    #[test]
    fn game_arguments_expand_values_and_feature_rules() {
        let values = BTreeMap::new();
        let features = BTreeMap::from([("is_quick_play_multiplayer", false)]);
        let arguments = json!([
            {
                "rules": [{
                    "action": "allow",
                    "features": {"is_quick_play_multiplayer": true}
                }],
                "value": ["--quickPlayMultiplayer", "${quickPlayMultiplayer}"]
            }
        ]);
        let mut actual = Vec::new();
        append_argument_list(
            &mut actual,
            arguments.as_array().unwrap(),
            &values,
            &features,
        )
        .unwrap();
        assert!(actual.is_empty());
    }

    #[test]
    fn unsupported_argument_placeholders_fail_closed() {
        assert!(substitute("${unknown}", &BTreeMap::new()).is_err());
        assert!(!evaluate_rules(
            &json!([{"action":"allow", "features":{"missing_feature":true}}]),
            &BTreeMap::new()
        ));
    }
}
