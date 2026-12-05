//! Updates from this repository's GitHub releases, through fastframe-update
//! (https://github.com/crmne/fastframe/tree/v0.18.0/crates/fastframe-update).
//!
//! A worker checks once a day, verifies the release's signed checksums with
//! the key below, and downloads it. Nothing installs until the streamer
//! clicks Restart to update, so a game or a prediction is never cut off.

use fastframe_update::{CHECK_INTERVAL, Prepared, ReqwestTransport, UpdateConfig, Updater};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Names the release assets, the marker file and the `--version` answer.
pub const SLUG: &str = "auto-predictions";

pub const UPDATES: UpdateConfig = UpdateConfig {
    // The private half signs releases in CI and never enters the repository.
    publisher_key: Some(include_str!("../assets/update-public-key.hex")),
    // The app's old name on purpose: the updater uses it to recognise
    // installed copies (fastframe-update, detect.rs), so it stays.
    ..UpdateConfig::new("MythicDrop/lol-twitch-predictions", "Auto Predictions for League", SLUG, env!("CARGO_PKG_VERSION"))
};

/// How often the worker wakes to see whether a check is due.
const WAKE: Duration = Duration::from_secs(10 * 60);
/// Lets the window and the bot settle before the first check.
const FIRST_CHECK: Duration = Duration::from_secs(30);

#[derive(Default)]
pub enum State {
    #[default]
    Idle,
    /// Downloaded and verified; installs on restart.
    Ready(Prepared),
    /// A newer release this copy can't install itself (no marker file next
    /// to it, say): send the streamer to the release page.
    Elsewhere { version: String, url: String },
}

/// What the window reads; shared with the worker.
#[derive(Clone, Default)]
pub struct Updates {
    state: Arc<Mutex<State>>,
    enabled: Arc<AtomicBool>,
}

/// What the window shows.
pub enum Shown {
    Ready(String),
    Elsewhere { version: String, url: String },
}

impl Updates {
    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }

    pub fn shown(&self) -> Option<Shown> {
        match &*self.state.lock().ok()? {
            State::Idle => None,
            State::Ready(p) => Some(Shown::Ready(p.version().to_owned())),
            State::Elsewhere { version, url } => Some(Shown::Elsewhere { version: version.clone(), url: url.clone() }),
        }
    }

    fn set(&self, s: State, ctx: &Arc<Mutex<Option<egui::Context>>>) {
        if let Ok(mut state) = self.state.lock() {
            *state = s;
        }
        if let Some(ctx) = ctx.lock().ok().and_then(|c| c.clone()) {
            ctx.request_repaint();
        }
    }

    /// Deletes a downloaded update that will never be installed.
    pub fn discard(&self) {
        if let Ok(mut s) = self.state.lock()
            && let State::Ready(p) = std::mem::take(&mut *s) {
                p.discard();
            }
    }

    /// Hands the download to fastframe's helper, which waits for this process
    /// to exit, installs, relaunches and rolls back if the new version fails
    /// to start. The caller exits right after `Ok`.
    pub fn restart(&self) -> Result<(), String> {
        let prepared = match self.state.lock().map(|mut s| std::mem::take(&mut *s)) {
            Ok(State::Ready(p)) => p,
            Ok(other) => {
                if let Ok(mut s) = self.state.lock() {
                    *s = other;
                }
                return Err("No update is ready yet.".into());
            }
            Err(_) => return Err("No update is ready yet.".into()),
        };
        updater().map_err(|e| e.to_string())?.handoff(prepared, Vec::new()).map_err(|e| format!("{e:#}"))
    }

    /// Runs the daily check on its own thread for as long as the app runs.
    pub fn start(&self, ctx: Arc<Mutex<Option<egui::Context>>>) {
        let me = self.clone();
        let _ = std::thread::Builder::new().name("updates".into()).spawn(move || {
            let Ok(updater) = updater() else { return };
            // A download an earlier run made and nobody installed.
            if let Ok(Some(p)) = updater.kept() {
                me.set(State::Ready(p), &ctx);
            }
            std::thread::sleep(FIRST_CHECK);
            let mut last: Option<Instant> = None;
            loop {
                let due = last.is_none_or(|t| t.elapsed() >= CHECK_INTERVAL);
                let waiting = matches!(me.shown(), Some(Shown::Ready(_)));
                if due && !waiting && me.enabled.load(Ordering::Relaxed) {
                    last = Some(Instant::now());
                    // A failed check (offline, GitHub down) just waits a day.
                    let _ = me.check(&updater, &ctx);
                }
                std::thread::sleep(WAKE);
            }
        });
    }

    fn check(&self, updater: &Updater, ctx: &Arc<Mutex<Option<egui::Context>>>) -> Result<(), Error> {
        let Some(release) = updater.check()? else { return Ok(()) };
        // Only a release whose checksums.txt carries our signature.
        let verified = updater.verify(&release)?;
        match updater.installable(&verified) {
            Ok(_) => {
                let prepared = updater.download(&release, |_, _| {})?;
                self.set(State::Ready(prepared), ctx);
            }
            Err(_) => self.set(State::Elsewhere { version: release.version, url: release.url }, ctx),
        }
        Ok(())
    }
}

type Error = Box<dyn std::error::Error + Send + Sync>;

fn updater() -> Result<Updater, Error> {
    let updater = Updater::new(UPDATES, ReqwestTransport::new(reqwest::blocking::Client::builder())?);
    // Debug builds only: releases from a loopback feed, for end-to-end tests
    // of the whole update (fastframe's Source::local accepts only 127.0.0.1).
    #[cfg(debug_assertions)]
    if let Ok(base) = std::env::var("AUTO_PREDICTIONS_UPDATE_FEED") {
        return Ok(updater.with_source(fastframe_update::Source::local(&base)?));
    }
    Ok(updater)
}
