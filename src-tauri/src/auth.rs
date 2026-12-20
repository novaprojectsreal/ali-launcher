use keyring::Entry;
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use zeroize::Zeroizing;

const API_ORIGIN: &str = "https://oyna.ejdermc.com.tr";
const KEYRING_SERVICE: &str = "com.lavuk.launcher";
const KEYRING_USER: &str = "lavuk-auth-session";
const AUTH_FAILURE: &str = "Adınız veya şifreniz yanlış.";
const SERVER_UNAVAILABLE: &str = "Sunucuya bağlanılamadı. Daha sonra tekrar deneyin.";

#[derive(Debug)]
pub enum AuthError {
    InvalidCredentials,
    ServerUnavailable,
    Storage(String),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct StoredSession {
    username: String,
    token: String,
    expires_at: u64,
}

#[derive(Deserialize)]
struct ChallengeResponse {
    success: bool,
    nonce: Option<String>,
}

#[derive(Deserialize)]
struct LoginResponse {
    success: bool,
    username: Option<String>,
    token: Option<String>,
    expires_at: Option<u64>,
}

#[derive(Deserialize)]
struct SessionResponse {
    success: bool,
    username: Option<String>,
}

#[derive(Serialize)]
struct UsernameRequest<'a> {
    username: &'a str,
}

#[derive(Serialize)]
struct LoginRequest<'a> {
    username: &'a str,
    password: &'a str,
    nonce: &'a str,
}

fn client() -> Result<Client, AuthError> {
    Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .user_agent("Ali-Launcher/0.1.0")
        .build()
        .map_err(|_| AuthError::ServerUnavailable)
}

fn store() -> Result<Entry, AuthError> {
    Entry::new(KEYRING_SERVICE, KEYRING_USER).map_err(|error| {
        AuthError::Storage(format!("Hesap oturumu güvenli depoya erişemedi: {error}"))
    })
}

fn read_session() -> Result<Option<StoredSession>, AuthError> {
    let entry = store()?;
    match entry.get_password() {
        Ok(value) => serde_json::from_str(&value)
            .map(Some)
            .map_err(|error| AuthError::Storage(format!("Oturum kaydı okunamadı: {error}"))),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(AuthError::Storage(format!(
            "Hesap oturumu güvenli depodan okunamadı: {error}"
        ))),
    }
}

fn save_session(session: &StoredSession) -> Result<(), AuthError> {
    let entry = store()?;
    let value = serde_json::to_string(session)
        .map_err(|error| AuthError::Storage(format!("Oturum kaydı hazırlanamadı: {error}")))?;
    entry.set_password(&value).map_err(|error| {
        AuthError::Storage(format!(
            "Hesap oturumu Windows Güvenli Deposu'na kaydedilemedi: {error}"
        ))
    })
}

fn delete_session() -> Result<(), AuthError> {
    let entry = store()?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(AuthError::Storage(format!(
            "Hesap oturumu güvenli depodan silinemedi: {error}"
        ))),
    }
}

fn server_url(path: &str) -> String {
    format!("{API_ORIGIN}/api/v1/auth/{path}")
}

pub async fn login(username: String, password: String) -> Result<String, AuthError> {
    let username = username.trim();
    let password = Zeroizing::new(password);
    if username.is_empty() || password.is_empty() {
        return Err(AuthError::InvalidCredentials);
    }
    if username.len() > 64 || password.len() > 256 {
        return Err(AuthError::InvalidCredentials);
    }
    let client = client()?;

    let challenge = client
        .post(server_url("challenge"))
        .json(&UsernameRequest { username })
        .send()
        .await
        .map_err(|_| AuthError::ServerUnavailable)?;
    if challenge.status() == StatusCode::TOO_MANY_REQUESTS {
        return Err(AuthError::InvalidCredentials);
    }
    if !challenge.status().is_success() {
        return Err(AuthError::ServerUnavailable);
    }
    let challenge: ChallengeResponse = challenge
        .json()
        .await
        .map_err(|_| AuthError::ServerUnavailable)?;
    let nonce = challenge.nonce.ok_or(AuthError::ServerUnavailable)?;
    if !challenge.success {
        return Err(AuthError::ServerUnavailable);
    }

    let response = client
        .post(server_url("login"))
        .json(&LoginRequest {
            username,
            password: password.as_str(),
            nonce: &nonce,
        })
        .send()
        .await
        .map_err(|_| AuthError::ServerUnavailable)?;
    if matches!(
        response.status(),
        StatusCode::UNAUTHORIZED | StatusCode::TOO_MANY_REQUESTS
    ) {
        return Err(AuthError::InvalidCredentials);
    }
    if !response.status().is_success() {
        return Err(AuthError::ServerUnavailable);
    }
    let response: LoginResponse = response
        .json()
        .await
        .map_err(|_| AuthError::ServerUnavailable)?;
    if !response.success {
        return Err(AuthError::InvalidCredentials);
    }
    let session = StoredSession {
        username: response.username.ok_or(AuthError::ServerUnavailable)?,
        token: response.token.ok_or(AuthError::ServerUnavailable)?,
        expires_at: response.expires_at.ok_or(AuthError::ServerUnavailable)?,
    };
    if session.token.len() < 32 || session.expires_at <= now_epoch() {
        return Err(AuthError::ServerUnavailable);
    }
    save_session(&session)?;
    Ok(session.username)
}

pub async fn verify_saved_session() -> Result<Option<String>, AuthError> {
    let Some(session) = read_session()? else {
        return Ok(None);
    };
    if session.expires_at <= now_epoch() {
        delete_session()?;
        return Ok(None);
    }
    let response = client()?
        .get(server_url("session"))
        .bearer_auth(&session.token)
        .send()
        .await
        .map_err(|_| AuthError::ServerUnavailable)?;
    if response.status() == StatusCode::UNAUTHORIZED {
        delete_session()?;
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err(AuthError::ServerUnavailable);
    }
    let response: SessionResponse = response
        .json()
        .await
        .map_err(|_| AuthError::ServerUnavailable)?;
    if !response.success {
        delete_session()?;
        return Ok(None);
    }
    Ok(response.username)
}

pub async fn logout() -> Result<bool, AuthError> {
    let session = read_session()?;
    let revoked = match (session, client()) {
        (Some(session), Ok(client)) => client
            .post(server_url("logout"))
            .bearer_auth(&session.token)
            .send()
            .await
            .map(|response| response.status().is_success())
            .unwrap_or(false),
        (None, _) => true,
        (Some(_), Err(_)) => false,
    };
    delete_session()?;
    Ok(revoked)
}

pub fn unavailable_message() -> &'static str {
    SERVER_UNAVAILABLE
}

pub fn credentials_message() -> &'static str {
    AUTH_FAILURE
}

fn now_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::{client, server_url, AUTH_FAILURE, SERVER_UNAVAILABLE};

    #[test]
    fn auth_requests_use_fixed_https_origin() {
        assert_eq!(
            server_url("login"),
            "https://oyna.ejdermc.com.tr/api/v1/auth/login"
        );
        assert!(client().is_ok());
    }

    #[test]
    fn authentication_errors_are_generic_and_stable() {
        assert_eq!(AUTH_FAILURE, "Adınız veya şifreniz yanlış.");
        assert_eq!(
            SERVER_UNAVAILABLE,
            "Sunucuya bağlanılamadı. Daha sonra tekrar deneyin."
        );
    }
}
