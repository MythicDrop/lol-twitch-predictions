//! League Client (LCU) access.
//!
//! The client runs a local HTTPS API on 127.0.0.1 with a certificate from
//! Riot's own root and a per-launch password. We find the port + password from the running
//! `LeagueClientUx.exe` command line (any install path), with the `lockfile` as
//! a fallback, then read three endpoints:
//!   - `/lol-gameflow/v1/gameflow-phase` — where the client is (lobby, champ select, game…)
//!   - `/lol-gameflow/v1/session`        — the queue, for the champ-select gate
//!   - `/lol-end-of-game/v1/eog-stats-block` — remake flag + which team won
//!
//! Kills/deaths bets read your score from the same end-of-game stats block,
//! so the app never talks to the in-game Live Client API on port 2999.

mod lockfile;
mod process;

use crate::prediction::{EogStatsBlock, GameflowSession};
use std::time::Duration;

/// Port + password for one launch of the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credentials {
    pub port: u16,
    pub password: String,
}

/// Find the running client. Blocking (walks the process table); call it from
/// `spawn_blocking` in async code.
pub fn discover() -> Option<Credentials> {
    process::discover().or_else(lockfile::discover)
}

/// A tiny LCU HTTP client bound to one launch's credentials.
pub struct LcuClient {
    client: reqwest::Client,
    origin: String,
    password: String,
}

/// Riot's root for the League client's local HTTPS API.
fn riot_root() -> Result<reqwest::Certificate, String> {
    reqwest::Certificate::from_pem(include_bytes!("../../assets/riotgames.pem")).map_err(|e| e.to_string())
}

impl LcuClient {
    pub fn new(creds: &Credentials) -> Result<Self, String> {
        Ok(Self {
            // The LCU's certificate is issued by Riot's own root, which Riot
            // publishes at https://static.developer.riotgames.com/docs/lol/riotgames.pem
            // (SHA-256 CA:8C:9D:32:...:4E:A3, valid to 2043). Trust only that
            // root, so another program listening on the port can't pose as the
            // client and read the password (TCASVS V5.1).
            client: reqwest::Client::builder()
                .tls_built_in_root_certs(false)
                .add_root_certificate(riot_root()?)
                .timeout(Duration::from_secs(5))
                .build()
                .map_err(|e| e.to_string())?,
            origin: format!("https://127.0.0.1:{}", creds.port),
            password: creds.password.clone(),
        })
    }

    async fn get<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let resp = self
            .client
            .get(format!("{}{path}", self.origin))
            .basic_auth("riot", Some(&self.password))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("LCU {path} returned {}", resp.status()));
        }
        resp.json::<T>().await.map_err(|e| e.to_string())
    }

    /// The phase is a bare JSON string, e.g. `"ChampSelect"`.
    pub async fn phase(&self) -> Result<String, String> {
        self.get("/lol-gameflow/v1/gameflow-phase").await
    }

    pub async fn session(&self) -> Result<GameflowSession, String> {
        self.get("/lol-gameflow/v1/session").await
    }

    pub async fn eog(&self) -> Result<EogStatsBlock, String> {
        self.get("/lol-end-of-game/v1/eog-stats-block").await
    }
}
