//! League Client (LCU) access.
//!
//! The client runs a local HTTPS API on 127.0.0.1 with a self-signed cert and a
//! per-launch password. We find the port + password from the running
//! `LeagueClientUx.exe` command line (any install path), with the `lockfile` as
//! a fallback, then read three endpoints:
//!   - `/lol-gameflow/v1/gameflow-phase` — where the client is (lobby, champ select, game…)
//!   - `/lol-gameflow/v1/session`        — the queue, for the champ-select gate
//!   - `/lol-end-of-game/v1/eog-stats-block` — remake flag + which team won
//!
//! During a game, the game itself serves the Live Client Data API on
//! 127.0.0.1:2999 (no password, no API key). Kills/deaths bets read your score
//! from it: https://developer.riotgames.com/docs/lol#game-client-api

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

impl LcuClient {
    pub fn new(creds: &Credentials) -> Result<Self, String> {
        Ok(Self {
            // The LCU only serves a self-signed cert on loopback. Accepting it is
            // limited to this client, which only ever talks to 127.0.0.1.
            client: reqwest::Client::builder()
                .danger_accept_invalid_certs(true)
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
