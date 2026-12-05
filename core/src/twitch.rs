//! Twitch sign-in (Device Code Grant, public client: no client secret) and the
//! Helix Predictions calls.
//!
//! Docs:
//!   https://dev.twitch.tv/docs/authentication/getting-tokens-oauth/#device-code-grant-flow
//!   https://dev.twitch.tv/docs/authentication/refresh-tokens/
//!   https://dev.twitch.tv/docs/api/reference/#create-prediction
//!   https://dev.twitch.tv/docs/api/reference/#end-prediction

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const ID: &str = "https://id.twitch.tv/oauth2";
const HELIX: &str = "https://api.twitch.tv/helix";
pub const SCOPES: &str = "channel:manage:predictions";

pub fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .expect("build HTTP client")
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// An error from Twitch with its HTTP status (0 = network error, no response).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelixError {
    pub status: u16,
    pub message: String,
}

impl HelixError {
    fn net(e: impl std::fmt::Display) -> Self {
        Self { status: 0, message: e.to_string() }
    }
}

impl std::fmt::Display for HelixError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.status)
    }
}

/// Twitch rejects a create with HTTP 400 while another prediction is running.
/// The docs word it "already has a prediction that's running"; the live API has
/// also been seen returning "...already active, only one allowed at a time".
pub fn is_active_prediction_conflict(e: &HelixError) -> bool {
    if e.status != 400 {
        return false;
    }
    let m = e.message.to_lowercase();
    m.contains("already active") || m.contains("already has a prediction")
}

// ---------------------------------------------------------------- tokens ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenRecord {
    pub access_token: String,
    pub refresh_token: String,
    /// Unix seconds.
    pub expires_at: u64,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub login: String,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    expires_in: u64,
}

impl TokenResponse {
    fn into_record(self, prev: Option<&TokenRecord>) -> TokenRecord {
        TokenRecord {
            access_token: self.access_token,
            refresh_token: self.refresh_token,
            expires_at: now_secs() + self.expires_in,
            user_id: prev.map(|p| p.user_id.clone()).unwrap_or_default(),
            login: prev.map(|p| p.login.clone()).unwrap_or_default(),
        }
    }
}

/// The signed-in token, kept on disk encrypted with DPAPI (`crate::secret`).
/// Device-flow refresh tokens are single-use, so every refresh must be saved
/// before the old one is forgotten.
pub struct TokenStore {
    pub file: PathBuf,
    pub record: TokenRecord,
}

/// Where versions before 0.3.1 kept the token, in plain JSON.
pub const LEGACY_TOKEN_FILE: &str = "twitch-token.json";

impl TokenStore {
    pub fn load(file: PathBuf) -> Option<Self> {
        if let Ok(sealed) = std::fs::read(&file) {
            let plain = crate::secret::unprotect(&sealed).ok()?;
            let record = serde_json::from_slice(&plain).ok()?;
            return Some(Self { file, record });
        }
        // An older version's plain file: encrypt it, then delete the plain copy.
        let legacy = file.with_file_name(LEGACY_TOKEN_FILE);
        let record = serde_json::from_str(&std::fs::read_to_string(&legacy).ok()?).ok()?;
        let store = Self { file, record };
        if store.save().is_ok() {
            let _ = std::fs::remove_file(&legacy);
        }
        Some(store)
    }

    pub fn save(&self) -> std::io::Result<()> {
        let sealed = crate::secret::protect(&serde_json::to_vec(&self.record)?)?;
        crate::store::write_atomic(&self.file, &sealed)
    }
}

async fn post_form(http: &reqwest::Client, url: &str, form: &[(&str, &str)]) -> Result<(u16, Value), HelixError> {
    let resp = http.post(url).form(form).send().await.map_err(HelixError::net)?;
    let status = resp.status().as_u16();
    let body = resp.json::<Value>().await.unwrap_or(Value::Null);
    Ok((status, body))
}

fn message_of(v: &Value) -> String {
    v.get("message").and_then(Value::as_str).unwrap_or_default().to_string()
}

// ----------------------------------------------------------- device flow ---

#[derive(Debug, Clone, Deserialize)]
pub struct DeviceStart {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    #[serde(default = "default_interval")]
    pub interval: u64,
    #[serde(default = "default_expires")]
    pub expires_in: u64,
}
fn default_interval() -> u64 {
    5
}
fn default_expires() -> u64 {
    1800
}

pub async fn device_start(http: &reqwest::Client, client_id: &str) -> Result<DeviceStart, HelixError> {
    let (status, body) = post_form(http, &format!("{ID}/device"), &[("client_id", client_id), ("scopes", SCOPES)]).await?;
    if !(200..300).contains(&status) {
        return Err(HelixError { status, message: format!("Twitch sign-in could not start: {}", message_of(&body)) });
    }
    serde_json::from_value(body).map_err(|e| HelixError { status: 502, message: e.to_string() })
}

pub enum Poll {
    Pending,
    SlowDown,
    Done(TokenRecord),
}

pub async fn device_poll(http: &reqwest::Client, client_id: &str, device_code: &str) -> Result<Poll, HelixError> {
    let (status, body) = post_form(
        http,
        &format!("{ID}/token"),
        &[
            ("client_id", client_id),
            ("scopes", SCOPES),
            ("device_code", device_code),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ],
    )
    .await?;
    if (200..300).contains(&status) {
        let t: TokenResponse = serde_json::from_value(body).map_err(|e| HelixError { status: 502, message: e.to_string() })?;
        return Ok(Poll::Done(t.into_record(None)));
    }
    match message_of(&body).as_str() {
        "authorization_pending" => Ok(Poll::Pending),
        "slow_down" => Ok(Poll::SlowDown),
        m => Err(HelixError { status, message: if m.is_empty() { "sign-in failed".into() } else { m.into() } }),
    }
}

// ----------------------------------------------------------------- Helix ---

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeRef {
    pub id: String,
    pub title: String,
}

/// A prediction we opened: its id and the outcome ids Twitch assigned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Created {
    pub id: String,
    pub outcomes: Vec<OutcomeRef>,
}

/// Map the winning choice to the outcome id recorded at create time (by title, not order).
pub fn winning_outcome_id(outcomes: &[OutcomeRef], want: &str) -> Option<String> {
    outcomes.iter().find(|o| o.title.eq_ignore_ascii_case(want)).map(|o| o.id.clone())
}

/// How many viewers bet on one outcome, and how many Channel Points.
/// Twitch shows the first outcome in BLUE and the second in PINK.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutcomeTotal {
    pub title: String,
    pub users: u64,
    pub points: u64,
}

/// `outcomes` from a Get Predictions item: `users` and `channel_points` per outcome.
pub fn parse_totals(outcomes: &Value) -> Vec<OutcomeTotal> {
    outcomes
        .as_array()
        .map(|a| {
            a.iter()
                .map(|o| OutcomeTotal {
                    title: o["title"].as_str().unwrap_or_default().to_string(),
                    users: o["users"].as_u64().unwrap_or(0),
                    points: o["channel_points"].as_u64().unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What the bot needs from Twitch. A trait so tests can swap in a fake.
#[allow(async_fn_in_trait)]
pub trait PredictionApi {
    async fn create(&mut self, title: &str, outcomes: &[&str], window_secs: u32) -> Result<Created, HelixError>;
    async fn resolve(&mut self, id: &str, winning_outcome_id: &str) -> Result<(), HelixError>;
    /// CANCELED refunds every viewer's Channel Points.
    async fn cancel(&mut self, id: &str) -> Result<(), HelixError>;
    /// Current bets on each outcome (GET /predictions, allowed by the manage scope).
    async fn totals(&mut self, id: &str) -> Result<Vec<OutcomeTotal>, HelixError>;
}

pub struct Helix {
    http: reqwest::Client,
    client_id: String,
    pub tokens: TokenStore,
}

impl Helix {
    pub fn new(http: reqwest::Client, client_id: String, tokens: TokenStore) -> Self {
        Self { http, client_id, tokens }
    }

    pub fn broadcaster_id(&self) -> &str {
        &self.tokens.record.user_id
    }

    async fn refresh(&mut self) -> Result<(), HelixError> {
        let rt = self.tokens.record.refresh_token.clone();
        let (status, body) = post_form(
            &self.http,
            &format!("{ID}/token"),
            &[("client_id", &self.client_id), ("grant_type", "refresh_token"), ("refresh_token", &rt)],
        )
        .await?;
        if !(200..300).contains(&status) {
            // Public-client refresh tokens expire after 30 days or once used.
            // Surface as 401 so the app asks the streamer to reconnect.
            return Err(HelixError { status: 401, message: format!("Twitch sign-in expired: {}", message_of(&body)) });
        }
        let t: TokenResponse = serde_json::from_value(body).map_err(|e| HelixError { status: 502, message: e.to_string() })?;
        self.tokens.record = t.into_record(Some(&self.tokens.record));
        self.tokens.save().map_err(HelixError::net)?;
        Ok(())
    }

    async fn call(&mut self, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<Value, HelixError> {
        if now_secs() + 60 > self.tokens.record.expires_at {
            self.refresh().await?;
        }
        for attempt in 0..2 {
            let mut req = self
                .http
                .request(method.clone(), format!("{HELIX}{path}"))
                .bearer_auth(&self.tokens.record.access_token)
                .header("Client-Id", &self.client_id);
            if let Some(b) = &body {
                req = req.json(b);
            }
            let resp = req.send().await.map_err(HelixError::net)?;
            let status = resp.status().as_u16();
            if status == 401 && attempt == 0 {
                self.refresh().await?;
                continue;
            }
            let text = resp.text().await.unwrap_or_default();
            if !(200..300).contains(&status) {
                return Err(HelixError { status, message: text });
            }
            return Ok(if text.is_empty() { Value::Null } else { serde_json::from_str(&text).unwrap_or(Value::Null) });
        }
        unreachable!("loop returns on the second attempt")
    }

    /// Who owns the token: (user id, login).
    pub async fn me(&mut self) -> Result<(String, String), HelixError> {
        let v = self.call(reqwest::Method::GET, "/users", None).await?;
        let u = &v["data"][0];
        match (u["id"].as_str(), u["login"].as_str()) {
            (Some(id), Some(login)) => Ok((id.to_string(), login.to_string())),
            _ => Err(HelixError { status: 502, message: "could not read the signed-in Twitch user".into() }),
        }
    }
}

impl PredictionApi for Helix {
    async fn create(&mut self, title: &str, outcomes: &[&str], window_secs: u32) -> Result<Created, HelixError> {
        let body = json!({
            "broadcaster_id": self.broadcaster_id(),
            "title": title,
            "outcomes": outcomes.iter().map(|t| json!({ "title": t })).collect::<Vec<_>>(),
            "prediction_window": window_secs,
        });
        let v = self.call(reqwest::Method::POST, "/predictions", Some(body)).await?;
        let d = &v["data"][0];
        let id = d["id"].as_str().unwrap_or_default().to_string();
        let outcomes: Vec<OutcomeRef> = serde_json::from_value(d["outcomes"].clone()).unwrap_or_default();
        if id.is_empty() || outcomes.is_empty() {
            return Err(HelixError { status: 502, message: "unexpected create response".into() });
        }
        Ok(Created { id, outcomes })
    }

    async fn resolve(&mut self, id: &str, winning_outcome_id: &str) -> Result<(), HelixError> {
        let body = json!({
            "broadcaster_id": self.broadcaster_id(),
            "id": id,
            "status": "RESOLVED",
            "winning_outcome_id": winning_outcome_id,
        });
        self.call(reqwest::Method::PATCH, "/predictions", Some(body)).await.map(|_| ())
    }

    async fn cancel(&mut self, id: &str) -> Result<(), HelixError> {
        let body = json!({ "broadcaster_id": self.broadcaster_id(), "id": id, "status": "CANCELED" });
        self.call(reqwest::Method::PATCH, "/predictions", Some(body)).await.map(|_| ())
    }

    async fn totals(&mut self, id: &str) -> Result<Vec<OutcomeTotal>, HelixError> {
        // Both values are Twitch ids (digits / a UUID), so they need no escaping.
        let path = format!("/predictions?broadcaster_id={}&id={}", self.broadcaster_id(), id);
        let v = self.call(reqwest::Method::GET, &path, None).await?;
        Ok(parse_totals(&v["data"][0]["outcomes"]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflict_detection_matches_both_wordings() {
        let e = |s, m: &str| HelixError { status: s, message: m.into() };
        assert!(is_active_prediction_conflict(&e(400, "prediction event already active, only one allowed at a time")));
        assert!(is_active_prediction_conflict(&e(400, "The broadcaster already has a prediction that's running")));
        assert!(!is_active_prediction_conflict(&e(500, "already active")));
        assert!(!is_active_prediction_conflict(&e(400, "title too long")));
    }

    #[test]
    fn winning_outcome_is_matched_by_title() {
        let o = vec![
            OutcomeRef { id: "b".into(), title: "Lose".into() },
            OutcomeRef { id: "a".into(), title: "Win".into() },
        ];
        assert_eq!(winning_outcome_id(&o, "Win").as_deref(), Some("a"));
        assert_eq!(winning_outcome_id(&o, "lose").as_deref(), Some("b"));
        assert_eq!(winning_outcome_id(&o, "Yes"), None);
        assert_eq!(winning_outcome_id(&[], "Win"), None);
    }

    #[test]
    fn totals_parse_the_get_predictions_shape() {
        let v = serde_json::json!([
            { "id": "a", "title": "Win", "users": 15, "channel_points": 14200, "top_predictors": null, "color": "BLUE" },
            { "id": "b", "title": "Lose", "users": 9, "channel_points": 8700, "top_predictors": null, "color": "PINK" }
        ]);
        let t = parse_totals(&v);
        assert_eq!(t, vec![
            OutcomeTotal { title: "Win".into(), users: 15, points: 14200 },
            OutcomeTotal { title: "Lose".into(), users: 9, points: 8700 },
        ]);
        assert!(parse_totals(&serde_json::Value::Null).is_empty());
    }

    #[test]
    fn device_start_parses_twitch_shape() {
        let v = serde_json::json!({
            "device_code": "dc", "expires_in": 1800, "interval": 5,
            "user_code": "ABCDEFGH", "verification_uri": "https://www.twitch.tv/activate"
        });
        let d: DeviceStart = serde_json::from_value(v).unwrap();
        assert_eq!(d.user_code, "ABCDEFGH");
        assert_eq!(d.interval, 5);
    }

    #[test]
    fn an_old_plain_token_file_is_encrypted_and_removed() {
        let dir = std::env::temp_dir().join(format!("ap-token-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let legacy = dir.join(LEGACY_TOKEN_FILE);
        std::fs::write(&legacy, r#"{"access_token":"plainA1","refresh_token":"plainR1","expires_at":1}"#).unwrap();
        let file = dir.join("twitch-token.dat");

        let store = TokenStore::load(file.clone()).unwrap();
        assert_eq!(store.record.access_token, "plainA1");
        assert!(!legacy.exists(), "the plain copy is deleted");
        let sealed = std::fs::read(&file).unwrap();
        #[cfg(windows)]
        assert!(!sealed.windows(7).any(|w| w == b"plainR1"), "refresh token readable on disk");

        // And it loads back from the encrypted file alone.
        assert_eq!(TokenStore::load(file).unwrap().record.refresh_token, "plainR1");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
