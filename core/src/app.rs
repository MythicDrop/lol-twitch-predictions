//! The app around the bot, with no window: loads and saves the files, runs the
//! bot every 2 seconds, signs in to Twitch with a device code, and carries out
//! the streamer's clicks. A window shows `Core::snapshot` and calls these.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

use crate::bot::{self, HistoryEntry, PredictionView};
use crate::store::{self, AppSettings};
use crate::twitch::{self, Helix, Poll, TokenStore};

pub type LiveBot = bot::Bot<bot::LiveLeague, Helix>;
pub type Shared = Arc<Mutex<Core>>;
/// Called whenever something the window shows changed.
pub type Changed = Arc<dyn Fn() + Send + Sync>;

/// Set at build time (`TWITCH_CLIENT_ID=... cargo build`) so streamers never
/// have to register a Twitch app. `settings.json` can override it.
const BUILT_IN_CLIENT_ID: Option<&str> = option_env!("TWITCH_CLIENT_ID");

/// Same folder the Tauri build used, so sign-in, settings and history carry over.
pub const APP_ID: &str = "io.github.mythicdrop.autopredictions";

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// `%APPDATA%\io.github.mythicdrop.autopredictions` on Windows.
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(APP_ID)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginView {
    pub user_code: String,
    pub verification_uri: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub id: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TwitchView {
    pub connected: bool,
    pub login: String,
    pub expired: bool,
}

/// Everything a window draws, copied out so drawing never holds the lock.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub onboarded: bool,
    pub login: Option<LoginView>,
    pub twitch: TwitchView,
    pub league_connected: bool,
    pub prediction: PredictionView,
    pub settings: AppSettings,
    pub history: Vec<HistoryEntry>,
    /// Skip this game is on: the next champ select opens nothing.
    pub skip_next: bool,
    pub notice: Option<Notice>,
    /// Everything was deleted; the window exits.
    pub removed: bool,
}

pub struct Core {
    pub dir: PathBuf,
    pub bot: LiveBot,
    pub login: Option<LoginView>,
    /// Bumped to cancel an in-flight sign-in.
    login_gen: u64,
    pub notice: Option<Notice>,
    /// Set once the data folder is gone, so the window can exit.
    removed: bool,
}

impl Core {
    pub fn load(dir: PathBuf) -> Self {
        let settings: AppSettings = store::load_json::<AppSettings>(&dir.join("settings.json")).unwrap_or_default().sanitized();
        let mut data: bot::Persisted = store::load_json(&dir.join("state.json")).unwrap_or_default();
        bot::prune_history(&mut data.history, (now() * 1000.0) as u64);
        let state_file = dir.join("state.json");
        let mut core = Core {
            bot: bot::Bot::new(bot::LiveLeague::new(), None, settings, data, Box::new(move |p| store::save_json(&state_file, p))),
            dir,
            login: None,
            login_gen: 0,
            notice: None,
            removed: false,
        };
        if let (Some(client_id), Some(tokens)) = (core.client_id(), TokenStore::load(core.token_file())) {
            core.bot.twitch = Some(Helix::new(twitch::http(), client_id, tokens));
        }
        core
    }

    pub fn client_id(&self) -> Option<String> {
        let own = &self.bot.settings.twitch_client_id;
        if !own.is_empty() {
            return Some(own.clone());
        }
        BUILT_IN_CLIENT_ID.filter(|s| !s.trim().is_empty()).map(|s| s.trim().to_string())
    }

    fn token_file(&self) -> PathBuf {
        self.dir.join("twitch-token.dat")
    }

    /// Drops the Twitch connection and returns the request that asks Twitch
    /// to forget the token too (best effort).
    fn sign_out(&mut self) -> Option<impl std::future::Future<Output = ()> + Send + 'static> {
        let (h, client_id) = (self.bot.twitch.take()?, self.client_id()?);
        let token = h.tokens.record.access_token.clone();
        Some(async move {
            let _ = twitch::http()
                .post("https://id.twitch.tv/oauth2/revoke")
                .form(&[("client_id", client_id.as_str()), ("token", token.as_str())])
                .send()
                .await;
        })
    }

    fn save_settings(&self) {
        store::save_json(&self.dir.join("settings.json"), &self.bot.settings);
    }

    fn notify(&mut self, text: impl Into<String>) {
        let id = self.notice.as_ref().map_or(1, |n| n.id + 1);
        self.notice = Some(Notice { id, text: text.into() });
    }

    pub fn snapshot(&self) -> Snapshot {
        let tw = self.bot.twitch.as_ref();
        Snapshot {
            onboarded: self.bot.settings.onboarded,
            login: self.login.clone(),
            twitch: TwitchView {
                connected: tw.is_some(),
                login: tw.map(|h| h.tokens.record.login.clone()).unwrap_or_default(),
                expired: self.bot.auth_failed,
            },
            league_connected: self.bot.league_connected(),
            prediction: self.bot.view(now()),
            settings: self.bot.settings.clone(),
            history: self.bot.data.history.clone(),
            skip_next: self.bot.data.skip_next,
            notice: self.notice.clone(),
            removed: self.removed,
        }
    }
}

// ------------------------------------------------------------- actions ---

/// What the streamer can do. The window sends these; `perform` runs them.
#[derive(Debug, Clone)]
pub enum Action {
    StartTwitchLogin,
    CancelTwitchLogin,
    FinishOnboarding,
    Refund,
    /// Boxed: the settings are much bigger than any other action.
    SaveSettings(Box<AppSettings>),
    DisconnectTwitch,
    /// Skip this game (true), or undo it.
    SkipNextGame(bool),
    /// The window ran this version; it says what's new when it changes.
    SeenVersion(String),
    /// Sign out of Twitch, then delete the data folder (TCASVS V3.3.5).
    /// Refused while a prediction is live, so chat's points are never stuck.
    RemoveAllData,
}

pub async fn perform(shared: &Shared, changed: &Changed, action: Action) {
    match action {
        Action::StartTwitchLogin => start_twitch_login(shared.clone(), changed.clone()).await,
        Action::CancelTwitchLogin => {
            let mut c = shared.lock().await;
            c.login_gen += 1;
            c.login = None;
        }
        Action::FinishOnboarding => {
            let mut c = shared.lock().await;
            c.bot.settings.onboarded = true;
            c.save_settings();
        }
        Action::Refund => {
            let mut c = shared.lock().await;
            if !c.bot.manual_cancel(now()).await {
                c.notify("There's no prediction to refund right now.");
            }
        }
        Action::SaveSettings(next) => {
            let next = *next;
            let mut c = shared.lock().await;
            // Only what the window edits; onboarding and the client ID stay.
            let s = AppSettings {
                colors: next.colors,
                icons: next.icons,
                title: next.title,
                window_secs: next.window_secs,
                queues: next.queues,
                bet: next.bet,
                paused: next.paused,
                surprise: next.surprise,
                notify: next.notify,
                labels: next.labels,
                auto_update: next.auto_update,
                overlay_hide: next.overlay_hide,
                overlay_hold_secs: next.overlay_hold_secs,
                quiet_cancel: next.quiet_cancel,
                quiet_min: next.quiet_min,
                ..c.bot.settings.clone()
            };
            c.bot.settings = s.sanitized();
            c.save_settings();
        }
        Action::SkipNextGame(on) => shared.lock().await.bot.set_skip_next(on),
        Action::SeenVersion(v) => {
            let mut c = shared.lock().await;
            if c.bot.settings.last_version != v {
                c.bot.settings.last_version = v;
                c.save_settings();
            }
        }
        Action::DisconnectTwitch => {
            let mut c = shared.lock().await;
            if let Some(revoke) = c.sign_out() {
                tokio::spawn(revoke);
            }
            let _ = std::fs::remove_file(c.token_file());
            let _ = std::fs::remove_file(c.dir.join(twitch::LEGACY_TOKEN_FILE));
            c.bot.auth_failed = false;
            c.bot.settings.onboarded = false;
            c.save_settings();
        }
        Action::RemoveAllData => {
            let mut c = shared.lock().await;
            if c.bot.data.open.is_some() {
                c.notify("Refund or finish this prediction first.");
            } else {
                c.login_gen += 1;
                c.login = None;
                // Waited for here, since the app exits right after.
                if let Some(revoke) = c.sign_out() {
                    revoke.await;
                }
                match std::fs::remove_dir_all(&c.dir) {
                    Ok(()) => c.removed = true,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => c.removed = true,
                    Err(e) => c.notify(format!("Couldn't delete your data. {e}")),
                }
            }
        }
    }
    changed();
}

async fn start_twitch_login(shared: Shared, changed: Changed) {
    let (client_id, gen) = {
        let mut c = shared.lock().await;
        let Some(id) = c.client_id() else {
            c.notify("This copy has no Twitch Client ID. See the README.");
            return;
        };
        c.login_gen += 1;
        (id, c.login_gen)
    };
    let http = twitch::http();
    let start = match twitch::device_start(&http, &client_id).await {
        Ok(s) => s,
        Err(e) => {
            shared.lock().await.notify(format!("Couldn't reach Twitch. {}", e.message));
            return;
        }
    };
    {
        let mut c = shared.lock().await;
        if c.login_gen != gen {
            return;
        }
        c.login = Some(LoginView { user_code: start.user_code.clone(), verification_uri: start.verification_uri.clone() });
    }
    changed();
    tokio::spawn(poll_login(shared, changed, http, client_id, start, gen));
}

async fn poll_login(shared: Shared, changed: Changed, http: reqwest::Client, client_id: String, start: twitch::DeviceStart, gen: u64) {
    let fail = |text: String| {
        let shared = shared.clone();
        let changed = changed.clone();
        async move {
            let mut c = shared.lock().await;
            if c.login_gen == gen {
                c.login = None;
                c.notify(text);
                drop(c);
                changed();
            }
        }
    };

    let deadline = now() + start.expires_in as f64;
    let mut wait = start.interval.max(1);
    loop {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        if shared.lock().await.login_gen != gen {
            return; // canceled, or a newer sign-in started
        }
        if now() > deadline {
            return fail("The code expired. Try connecting again.".into()).await;
        }
        match twitch::device_poll(&http, &client_id, &start.device_code).await {
            Ok(Poll::Pending) => {}
            Ok(Poll::SlowDown) => wait += 5,
            Ok(Poll::Done(record)) => {
                let file = shared.lock().await.token_file();
                let mut helix = Helix::new(http.clone(), client_id.clone(), TokenStore { file, record });
                match helix.me().await {
                    Ok((id, login)) => {
                        helix.tokens.record.user_id = id;
                        helix.tokens.record.login = login;
                        if let Err(e) = helix.tokens.save() {
                            return fail(format!("Couldn't save the Twitch sign-in: {e}")).await;
                        }
                        let mut c = shared.lock().await;
                        if c.login_gen != gen {
                            return;
                        }
                        c.bot.twitch = Some(helix);
                        c.bot.auth_failed = false;
                        c.login = None;
                        drop(c);
                        changed();
                    }
                    Err(e) => fail(format!("Twitch sign-in failed. {}", e.message)).await,
                }
                return;
            }
            Err(e) => return fail(format!("Twitch sign-in failed: {}", e.message)).await,
        }
    }
}

/// The bot's heartbeat: one tick every 2 seconds, forever.
pub async fn run(shared: Shared, changed: Changed) {
    let mut every = tokio::time::interval(Duration::from_secs(2));
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        shared.lock().await.bot.tick(now()).await;
        changed();
    }
}

/// The game always wins: run this app below normal CPU priority.
/// https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-setpriorityclass
#[cfg(windows)]
pub fn yield_to_the_game() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn SetPriorityClass(process: isize, class: u32) -> i32;
    }
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
    // SAFETY: GetCurrentProcess returns a pseudo-handle that needs no closing;
    // SetPriorityClass only reads it. A failure just leaves normal priority.
    let ok = unsafe { SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS) };
    if ok == 0 {
        crate::log!("[app] could not lower process priority");
    }
}
#[cfg(not(windows))]
pub fn yield_to_the_game() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn remove_all_data_deletes_the_folder() {
        let dir = std::env::temp_dir().join(format!("ap-remove-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("settings.json"), "{}").unwrap();
        std::fs::write(dir.join("twitch-token.dat"), b"sealed").unwrap();
        let shared: Shared = Arc::new(Mutex::new(Core::load(dir.clone())));
        let changed: Changed = Arc::new(|| {});

        perform(&shared, &changed, Action::RemoveAllData).await;

        assert!(!dir.exists(), "data folder still there");
        assert!(shared.lock().await.snapshot().removed);
    }

    #[tokio::test]
    async fn saving_keeps_colors_and_icons() {
        let dir = std::env::temp_dir().join(format!("ap-colors-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shared: Shared = Arc::new(Mutex::new(Core::load(dir.clone())));
        let changed: Changed = Arc::new(|| {});
        let mut colors = crate::store::Colors { shape: crate::store::Shape::Bar, ..Default::default() };
        *colors.look_mut() = crate::store::StyleLook { palette: crate::store::Palette::Custom, custom: [[255, 170, 40], [60, 200, 255]], card: [10, 40, 30], ..Default::default() };
        let icons = crate::store::Icons { win: "🦀".into(), ..Default::default() };
        let next = AppSettings { colors, icons: icons.clone(), ..AppSettings::default() };

        perform(&shared, &changed, Action::SaveSettings(Box::new(next))).await;

        let kept = shared.lock().await.bot.settings.clone();
        assert_eq!(kept.colors, colors);
        assert_eq!(kept.icons, icons);
        // And on disk, so they're still there after a restart.
        let on_disk: AppSettings = crate::store::load_json(&dir.join("settings.json")).expect("saved");
        assert_eq!(on_disk.colors, colors);
        assert_eq!(on_disk.icons, icons);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
