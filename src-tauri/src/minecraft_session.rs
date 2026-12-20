use keyring::Entry;
use serde::{Deserialize, Serialize};

const KEYRING_SERVICE: &str = "com.lavuk.launcher";
const KEYRING_USER: &str = "minecraft-account";

#[derive(Deserialize, Serialize)]
pub struct Account {
    pub id: String,
    pub name: String,
    access_token: String,
    #[serde(default)]
    xuid: Option<String>,
    expires_at: u64,
}

pub fn load_valid_account() -> Result<Option<Account>, String> {
    let entry = Entry::new(KEYRING_SERVICE, KEYRING_USER).map_err(|error| error.to_string())?;
    let value = match entry.get_password() {
        Ok(value) => value,
        Err(keyring::Error::NoEntry) => return Ok(None),
        Err(error) => return Err(format!("Oyun oturumu güvenli depodan okunamadı: {error}")),
    };
    let account: Account = serde_json::from_str(&value)
        .map_err(|error| format!("Oyun oturumu güvenli depoda geçersiz: {error}"))?;
    if serde_json::from_str::<serde_json::Value>(&value)
        .ok()
        .and_then(|value| value.get("refresh_token").cloned())
        .is_some()
    {
        let sanitized = serde_json::to_string(&account)
            .map_err(|error| format!("Eski oyun oturumu temizlenemedi: {error}"))?;
        entry.set_password(&sanitized).map_err(|error| {
            format!("Kullanılmayan yenileme belirteci güvenli depodan silinemedi: {error}")
        })?;
    }
    if account.expires_at <= now_epoch().saturating_add(60) {
        return Ok(None);
    }
    Ok(Some(account))
}

fn now_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl Account {
    pub fn id_without_dashes(&self) -> String {
        self.id.replace('-', "")
    }

    pub fn access_token(&self) -> &str {
        &self.access_token
    }

    pub fn xuid(&self) -> &str {
        self.xuid.as_deref().unwrap_or("")
    }
}
