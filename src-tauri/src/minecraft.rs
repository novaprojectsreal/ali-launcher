use futures_util::stream::{FuturesUnordered, StreamExt};
use reqwest::Client;
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const VERSION_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

pub fn game_directory(app: &AppHandle) -> Result<PathBuf, String> {
    let base = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    Ok(base.join("minecraft"))
}

pub(crate) async fn fetch_version_metadata(
    client: &Client,
    version: &str,
) -> Result<Value, String> {
    let manifest: Value = client
        .get(VERSION_MANIFEST)
        .send()
        .await
        .map_err(|error| format!("Minecraft manifesti indirilemedi: {error}"))?
        .error_for_status()
        .map_err(|error| error.to_string())?
        .json()
        .await
        .map_err(|error| format!("Minecraft manifesti okunamadı: {error}"))?;
    let version_entry = manifest["versions"]
        .as_array()
        .and_then(|versions| versions.iter().find(|entry| entry["id"] == version))
        .ok_or_else(|| format!("Minecraft {version} resmi sürüm listesinde bulunamadı."))?;
    let url = version_entry["url"]
        .as_str()
        .ok_or("Minecraft sürüm bilgisi URL'si eksik.")?;
    let expected_sha1 = version_entry["sha1"]
        .as_str()
        .ok_or("Minecraft sürüm bilgisi SHA-1 değeri eksik.")?;
    let bytes = client
        .get(url)
        .send()
        .await
        .map_err(|error| error.to_string())?
        .error_for_status()
        .map_err(|error| error.to_string())?
        .bytes()
        .await
        .map_err(|error| format!("Sürüm bilgisi okunamadı: {error}"))?;
    let actual_sha1 = format!("{:x}", Sha1::digest(&bytes));
    if !actual_sha1.eq_ignore_ascii_case(expected_sha1) {
        return Err("Minecraft sürüm bilgisi SHA-1 doğrulaması başarısız.".to_string());
    }
    serde_json::from_slice(&bytes).map_err(|error| format!("Sürüm bilgisi okunamadı: {error}"))
}

pub(crate) async fn install_files(
    app: &AppHandle,
    client: &Client,
    root: &Path,
    version: &str,
    metadata: &Value,
) -> Result<(), String> {
    let version_dir = root.join("versions").join(version);
    fs::create_dir_all(&version_dir).map_err(|error| error.to_string())?;
    let client_download = &metadata["downloads"]["client"];
    let client_path = version_dir.join(format!("{version}.jar"));
    download_file(
        client,
        client_download["url"]
            .as_str()
            .ok_or("Client download URL missing")?,
        &client_path,
        client_download["sha1"].as_str(),
    )
    .await?;

    let libraries = metadata["libraries"]
        .as_array()
        .ok_or("Sürüm kitaplıkları eksik.")?;
    for library in libraries {
        if !allowed_for_windows(library.get("rules")) {
            continue;
        }
        let artifact = &library["downloads"]["artifact"];
        if let (Some(url), Some(path)) = (artifact["url"].as_str(), artifact["path"].as_str()) {
            let local = safe_join(&root.join("libraries"), path)?;
            download_file(client, url, &local, artifact["sha1"].as_str()).await?;
        }
        if let Some(classifier) = library["natives"]["windows"].as_str() {
            let classifier = classifier.replace(
                "${arch}",
                if cfg!(target_pointer_width = "64") {
                    "64"
                } else {
                    "32"
                },
            );
            let native = &library["downloads"]["classifiers"][classifier];
            if let (Some(url), Some(path)) = (native["url"].as_str(), native["path"].as_str()) {
                let local = safe_join(&root.join("libraries"), path)?;
                download_file(client, url, &local, native["sha1"].as_str()).await?;
            }
        }
    }

    let asset_index = &metadata["assetIndex"];
    let asset_index_id = asset_index["id"].as_str().ok_or("Asset index id missing")?;
    if asset_index_id.is_empty()
        || !asset_index_id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "._-".contains(character))
    {
        return Err("Asset index id is invalid.".to_string());
    }
    let assets_dir = root.join("assets");
    let index_path = assets_dir
        .join("indexes")
        .join(format!("{asset_index_id}.json"));
    download_file(
        client,
        asset_index["url"]
            .as_str()
            .ok_or("Asset index URL missing")?,
        &index_path,
        asset_index["sha1"].as_str(),
    )
    .await?;
    let index: Value =
        serde_json::from_slice(&fs::read(&index_path).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())?;
    let objects = index["objects"]
        .as_object()
        .ok_or("Asset index biçimi geçersiz.")?;

    let mut downloads = FuturesUnordered::new();
    let mut scheduled = HashSet::new();
    for asset in objects.values() {
        let hash = match asset["hash"].as_str() {
            Some(hash) if is_sha1(hash) => hash.to_ascii_lowercase(),
            _ => continue,
        };
        if !scheduled.insert(hash.clone()) {
            continue;
        }
        let path = assets_dir.join("objects").join(&hash[..2]).join(&hash);
        if path.exists() && sha1_file(&path).await.ok().as_deref() == Some(&hash) {
            continue;
        }
        let url = format!(
            "https://resources.download.minecraft.net/{}/{}",
            &hash[..2],
            hash
        );
        let download_client = client.clone();
        downloads
            .push(async move { download_file(&download_client, &url, &path, Some(&hash)).await });
        while downloads.len() >= 12 {
            if let Some(result) = downloads.next().await {
                result?;
            }
        }
    }
    while let Some(result) = downloads.next().await {
        result?;
    }

    let metadata_path = version_dir.join(format!("{version}.json"));
    fs::write(
        metadata_path,
        serde_json::to_vec_pretty(metadata).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    let _ = app.emit("install-progress", "Resmî Minecraft dosyaları hazır");
    Ok(())
}

pub(crate) async fn download_file(
    client: &Client,
    url: &str,
    path: &Path,
    expected_sha1: Option<&str>,
) -> Result<(), String> {
    let url =
        reqwest::Url::parse(url).map_err(|error| format!("Geçersiz indirme URL'si: {error}"))?;
    if url.scheme() != "https" {
        return Err("Minecraft dosyaları yalnızca HTTPS üzerinden indirilebilir.".to_string());
    }
    if path.exists() {
        let valid = match expected_sha1 {
            Some(expected) => sha1_file(path)
                .await
                .ok()
                .is_some_and(|actual| actual.eq_ignore_ascii_case(expected)),
            None => true,
        };
        if valid {
            return Ok(());
        }
        tokio::fs::remove_file(path)
            .await
            .map_err(|error| format!("Bozuk dosya silinemedi ({}): {error}", path.display()))?;
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let response = client
        .get(url.as_str())
        .send()
        .await
        .map_err(|error| format!("İndirme başarısız: {url}: {error}"))?
        .error_for_status()
        .map_err(|error| format!("İndirme HTTP hatası: {url}: {error}"))?;
    let temporary_path = path.with_extension("ali-download");
    let mut file = tokio::fs::File::create(&temporary_path)
        .await
        .map_err(|error| error.to_string())?;
    let mut hasher = Sha1::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| format!("İndirme verisi okunamadı: {error}"))?;
        hasher.update(&chunk);
        file.write_all(&chunk)
            .await
            .map_err(|error| error.to_string())?;
    }
    file.flush().await.map_err(|error| error.to_string())?;
    if let Some(expected) = expected_sha1 {
        let actual = format!("{:x}", hasher.finalize());
        if !actual.eq_ignore_ascii_case(expected) {
            drop(file);
            let _ = tokio::fs::remove_file(&temporary_path).await;
            return Err(format!("Dosya SHA-1 doğrulaması başarısız: {}", url));
        }
    }
    drop(file);
    tokio::fs::rename(&temporary_path, path)
        .await
        .map_err(|error| error.to_string())
}

pub(crate) fn safe_join(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let path = Path::new(relative);
    if relative.is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(format!("Minecraft kitaplık yolu geçersiz: {relative}"));
    }
    Ok(root.join(path))
}

fn is_sha1(hash: &str) -> bool {
    hash.len() == 40 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

async fn sha1_file(path: &Path) -> Result<String, String> {
    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|error| error.to_string())?;
    let mut hasher = Sha1::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let length = file
            .read(&mut buffer)
            .await
            .map_err(|error| error.to_string())?;
        if length == 0 {
            break;
        }
        hasher.update(&buffer[..length]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub(crate) fn allowed_for_windows(rules: Option<&Value>) -> bool {
    let Some(rules) = rules.and_then(Value::as_array) else {
        return true;
    };
    let mut allowed = false;
    for rule in rules {
        let os = &rule["os"];
        if let Some(name) = os["name"].as_str() {
            if name != "windows" {
                continue;
            }
        }
        if let Some(arch) = os["arch"].as_str() {
            let matches = if cfg!(target_pointer_width = "64") {
                arch == "x86_64" || arch == "amd64"
            } else {
                arch == "x86"
            };
            if !matches {
                continue;
            }
        }
        allowed = rule["action"] == "allow";
    }
    allowed
}

#[cfg(test)]
mod tests {
    use super::{is_sha1, safe_join};
    use std::path::Path;

    #[test]
    fn library_paths_reject_traversal_and_absolute_paths() {
        let root = Path::new("libraries");
        assert!(safe_join(root, "../outside.dll").is_err());
        assert!(safe_join(root, r"C:\Windows\outside.dll").is_err());
        assert_eq!(
            safe_join(root, "org/example/library.jar").unwrap(),
            root.join("org/example/library.jar")
        );
    }

    #[test]
    fn asset_hashes_must_be_sha1_hex() {
        assert!(is_sha1("0123456789abcdef0123456789abcdef01234567"));
        assert!(!is_sha1("0123456789abcdef"));
        assert!(!is_sha1("0123456789abcdef0123456789abcdef0123456g"));
    }
}
