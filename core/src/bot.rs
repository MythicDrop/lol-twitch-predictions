//! The bot: polls the League client, drives the prediction state machine, and
//! carries out its intents on Twitch. League and Twitch are traits, so whole
//! games can be simulated in tests with fakes (see the bottom of this file).

use serde::{Deserialize, Serialize};
use std::time::Duration;

use crate::lcu::{Credentials, LcuClient};
use crate::prediction::{
    queue_gate, reconcile, CancelReason, CreateResult, EogStatsBlock, GameflowPhase, GameflowSession,
    OpenPrediction, Outcome, PredictionIntent, PredictionMachine, PredictionState, QueueGateDecision,
    ReconcileDecision,
};
use crate::store::{AppSettings, Bet};
use crate::twitch::{is_active_prediction_conflict, winning_outcome_id, OutcomeRef, OutcomeTotal, PredictionApi};

/// How long a result (won / lost / refunded) stays on screen.
const RESULT_SECS: f64 = 600.0;
const HISTORY_MAX: usize = 50;
/// Recent games older than this are dropped.
const HISTORY_DAYS: u64 = 7;

/// A number that differs each call, for Surprise me. Not for anything secret.
fn roll() -> u64 {
    use std::hash::{BuildHasher, RandomState};
    RandomState::new().hash_one(std::time::SystemTime::now())
}

/// Keeps the last `HISTORY_MAX` games from the past `HISTORY_DAYS` days.
pub fn prune_history(history: &mut Vec<HistoryEntry>, now_ms: u64) {
    let cutoff = now_ms.saturating_sub(HISTORY_DAYS * 24 * 60 * 60 * 1000);
    history.retain(|g| g.at >= cutoff);
    history.truncate(HISTORY_MAX);
}
/// How often to refresh the bet totals while viewers can still bet, and after.
const TOTALS_LIVE_SECS: f64 = 3.0;
const TOTALS_LOCKED_SECS: f64 = 30.0;
/// Twitch locks betting when the window ends; totals read this long after
/// that are final.
const LOCK_SETTLE_SECS: f64 = 5.0;

/// Too quiet to keep: fewer than `min` people predicted, or nobody picked one
/// of the two answers.
pub fn is_quiet(totals: &[OutcomeTotal], min: u32) -> bool {
    let people: u64 = totals.iter().map(|o| o.users).sum();
    totals.len() < 2 || totals.iter().any(|o| o.users == 0) || people < u64::from(min)
}

// ------------------------------------------------------------ League API ---

#[allow(async_fn_in_trait)]
pub trait League {
    /// Find + connect to the running client. False if it isn't running.
    async fn discover(&mut self) -> bool;
    fn disconnect(&mut self);
    async fn phase(&self) -> Result<String, String>;
    async fn session(&self) -> Result<GameflowSession, String>;
    async fn eog(&self) -> Result<EogStatsBlock, String>;
}

/// The real League client over the local LCU API.
#[derive(Default)]
pub struct LiveLeague {
    client: Option<LcuClient>,
}

impl League for LiveLeague {
    async fn discover(&mut self) -> bool {
        let creds: Option<Credentials> = tokio::task::spawn_blocking(crate::lcu::discover).await.ok().flatten();
        self.client = creds.and_then(|c| LcuClient::new(&c).ok());
        self.client.is_some()
    }
    fn disconnect(&mut self) {
        self.client = None;
    }
    async fn phase(&self) -> Result<String, String> {
        self.client.as_ref().ok_or("not connected")?.phase().await
    }
    async fn session(&self) -> Result<GameflowSession, String> {
        self.client.as_ref().ok_or("not connected")?.session().await
    }
    async fn eog(&self) -> Result<EogStatsBlock, String> {
        self.client.as_ref().ok_or("not connected")?.eog().await
    }
}

impl LiveLeague {
    pub fn new() -> Self {
        Self::default()
    }
}

// ------------------------------------------------------- persisted state ---

/// Our live prediction on Twitch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Open {
    pub id: String,
    pub outcomes: Vec<OutcomeRef>,
    pub title: String,
    pub queue: String,
    /// Unix seconds.
    pub opened_at: f64,
    pub window_secs: u32,
    /// What it asks. Older saves have none: they were all Win bets.
    #[serde(default)]
    pub bet: Bet,
    /// Its two answers, first choice first. Older saves have none: they used
    /// the bet's own (Win/Lose or Yes/No).
    #[serde(default)]
    pub choices: Option<[String; 2]>,
}

impl Open {
    pub fn choices(&self) -> [String; 2] {
        self.choices.clone().unwrap_or_else(|| self.bet.outcomes().map(String::from))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum JobKind {
    Resolve { winning_outcome_id: String, win: bool },
    Cancel { reason: String },
}

/// A resolve/cancel Twitch hasn't accepted yet. Saved, so a crash or a Twitch
/// outage can't leave viewers' points locked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    #[serde(flatten)]
    pub kind: JobKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    /// "win" | "loss" | "refund"
    pub result: String,
    pub queue: String,
    /// Unix milliseconds.
    pub at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Viewers who bet, and Channel Points bet in total (when Twitch told us).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewers: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<u64>,
    /// The question, for kills/deaths bets (Win bets leave it out).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Persisted {
    pub open: Option<Open>,
    pub pending: Vec<Job>,
    pub history: Vec<HistoryEntry>,
    /// Skip this game: no prediction at the next champ select, then back to normal.
    pub skip_next: bool,
}

// ---------------------------------------------------------------- the UI ---

/// What the status line shows; the window reads it from the snapshot.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PredictionView {
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closes_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_secs: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Bets per outcome, Win first (Twitch's blue) then Lose (pink).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcomes: Option<Vec<OutcomeTotal>>,
    /// Game mode of the live prediction, e.g. "Ranked Solo/Duo".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queue: Option<String>,
    /// Win's share of points (0-100) each time the totals changed while
    /// betting was open: the line on the live chart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series: Option<Vec<f32>>,
    /// The two answers, first choice first (Win/Lose, Yes/No, or the
    /// streamer's own labels).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<[String; 2]>,
    /// For a finished kills or deaths bet: [your count, the bet's N].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stat: Option<[u32; 2]>,
}

impl PredictionView {
    fn plain(state: &'static str) -> Self {
        Self { state, closes_at: None, window_secs: None, title: None, reason: None, outcomes: None, queue: None, series: None, labels: None, stat: None }
    }
    fn with(mut self, outcomes: Option<Vec<OutcomeTotal>>) -> Self {
        self.outcomes = outcomes;
        self
    }
    fn line(mut self, series: &[f32]) -> Self {
        self.series = (!series.is_empty()).then(|| series.to_vec());
        self
    }
    fn in_queue(mut self, queue: &str) -> Self {
        self.queue = Some(queue.to_string());
        self
    }
    fn because(state: &'static str, reason: &str) -> Self {
        Self { reason: Some(reason.to_string()), ..Self::plain(state) }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Shown {
    Nothing,
    Won,
    Lost,
    Refunded(String),
    Skipped(String),
}

/// Sentence for the status card + short note for the history list.
fn refund_words(reason: CancelReason) -> (&'static str, &'static str) {
    match reason {
        CancelReason::Remake => ("The game was a remake.", "Remake"),
        CancelReason::Dodge => ("Champ select ended before the game started.", "Dodge"),
        CancelReason::ClientCrash => ("League closed before the game ended.", "League closed"),
        CancelReason::Manual => ("You refunded it.", "Refunded"),
        CancelReason::StaleReconcile => ("The app was closed while that game ended.", "App was closed"),
        CancelReason::Aram | CancelReason::Custom => ("This game mode is turned off in Settings.", "Mode off"),
        CancelReason::Timeout => ("The game result couldn't be read.", "No result"),
        CancelReason::Quiet => ("Chat was quiet, so it was refunded.", "Quiet chat"),
    }
}

/// Turn a queue-gate reason into something a streamer understands.
fn skip_words(reason: &str) -> String {
    let r = reason.to_lowercase();
    if r.contains("solo/duo") {
        "Ranked Solo/Duo is turned off in Settings.".into()
    } else if r.contains("flex") {
        "Ranked Flex is turned off in Settings.".into()
    } else if r.contains("quickplay") || r.contains("normals") {
        "Normal games are turned off in Settings.".into()
    } else if r.contains("aram") {
        "ARAM is turned off in Settings.".into()
    } else if r.contains("custom") || r.contains("practice") {
        "Custom games are turned off in Settings.".into()
    } else if r.contains("ai") || r.contains("pve") {
        "Games against bots don't get predictions.".into()
    } else if r.contains("tft") {
        "TFT games don't get predictions.".into()
    } else if r.contains("arena") {
        "Arena games don't get predictions.".into()
    } else {
        "This game mode doesn't get predictions.".into()
    }
}

/// Queue ids as listed in MythicDrop's validated gate (420/440/400/430/490/450/0).
fn queue_name(s: &GameflowSession) -> String {
    let q = &s.game_data.queue;
    match q.id {
        Some(420) => "Ranked Solo/Duo",
        Some(440) => "Ranked Flex",
        Some(400) => "Normal Draft",
        Some(430) => "Normal Blind",
        Some(490) => "Quickplay",
        Some(450) => "ARAM",
        Some(0) => "Custom game",
        _ if q.game_mode.as_deref() == Some("ARAM") => "ARAM",
        _ => "League game",
    }
    .to_string()
}

// ------------------------------------------------------------------ bot ---

pub struct Bot<L: League, P: PredictionApi> {
    pub league: L,
    pub twitch: Option<P>,
    pub settings: AppSettings,
    pub data: Persisted,
    /// Set when Twitch rejected our sign-in; cleared by reconnecting.
    pub auth_failed: bool,
    save: Box<dyn FnMut(&Persisted) + Send>,
    machine: PredictionMachine,
    connected: bool,
    last_phase: Option<String>,
    awaiting_since: Option<f64>,
    retry_create: bool,
    needs_reconcile: bool,
    /// A champ select was skipped for `skip_next`; the skip is spent once that game starts.
    skipping: bool,
    current_queue: String,
    shown: Shown,
    shown_until: f64,
    /// Latest bet totals for the open prediction: (prediction id, totals).
    totals: Option<(String, Vec<OutcomeTotal>)>,
    totals_at: f64,
    /// When the totals were last read successfully.
    totals_ok_at: f64,
    /// The prediction already checked for a quiet chat.
    quiet_checked: Option<String>,
    /// Final totals of the prediction that just ended, for the result screen.
    ended_totals: Option<Vec<OutcomeTotal>>,
    /// Win share over time for the open prediction, then for the one that just ended.
    series: Vec<f32>,
    ended_series: Vec<f32>,
    /// Your (kills, deaths) from the end-of-game stats, for a kills/deaths bet.
    /// Nothing is read during the game itself.
    score: Option<(u32, u32)>,
    /// The question of the stat bet that just ended, for the result screen.
    ended_title: Option<String>,
    /// The answers of the prediction that just ended.
    ended_labels: Option<[String; 2]>,
    /// [your count, N] of the stat bet that just ended.
    ended_stat: Option<[u32; 2]>,
}

const SERIES_MAX: usize = 240;

fn open_first(open: &Option<Open>) -> String {
    open.as_ref().map_or_else(|| "Win".to_string(), |o| o.choices()[0].clone())
}

/// The first choice's share (Win or Yes) of all points bet, 0-100, rounded to 0.1.
fn win_share(t: &[OutcomeTotal], first: &str) -> Option<f32> {
    let total: u64 = t.iter().map(|o| o.points).sum();
    let win = t.iter().find(|o| o.title.eq_ignore_ascii_case(first))?.points;
    (total > 0).then(|| ((win as f64 / total as f64) * 1000.0).round() as f32 / 10.0)
}

impl<L: League, P: PredictionApi> Bot<L, P> {
    pub fn new(league: L, twitch: Option<P>, settings: AppSettings, data: Persisted, save: Box<dyn FnMut(&Persisted) + Send>) -> Self {
        let needs_reconcile = data.open.is_some();
        Self {
            machine: PredictionMachine::new(settings.machine()),
            league,
            twitch,
            settings,
            data,
            auth_failed: false,
            save,
            connected: false,
            last_phase: None,
            awaiting_since: None,
            retry_create: false,
            needs_reconcile,
            skipping: false,
            current_queue: "League game".into(),
            shown: Shown::Nothing,
            shown_until: 0.0,
            totals: None,
            totals_at: f64::NEG_INFINITY,
            totals_ok_at: f64::NEG_INFINITY,
            quiet_checked: None,
            ended_totals: None,
            series: Vec::new(),
            ended_series: Vec::new(),
            score: None,
            ended_title: None,
            ended_labels: None,
            ended_stat: None,
        }
    }

    pub fn league_connected(&self) -> bool {
        self.connected
    }

    fn persist(&mut self) {
        (self.save)(&self.data);
    }

    /// Skip this game (or undo it), from the window.
    pub fn set_skip_next(&mut self, on: bool) {
        if !on {
            self.skipping = false;
        }
        self.data.skip_next = on;
        self.persist();
    }

    fn twitch_ready(&self) -> bool {
        self.twitch.is_some() && !self.auth_failed
    }

    fn show(&mut self, s: Shown, now: f64, secs: f64) {
        self.shown = s;
        self.shown_until = now + secs;
    }

    /// One polling step. Call every ~2 seconds. `now` is unix seconds.
    pub async fn tick(&mut self, now: f64) {
        let retry_create = self.retry_create; // failed on an earlier tick, not this one
        if let Some(phase) = self.read_phase().await {
            if self.needs_reconcile {
                self.needs_reconcile = false;
                self.reconcile_on_start(&phase, now).await;
                self.last_phase = Some(phase);
            } else if self.last_phase.as_deref() != Some(phase.as_str()) {
                crate::log!("[lol] phase: {phase}");
                self.last_phase = Some(phase.clone());
                self.on_phase(&phase, now).await;
            }
        }

        if self.machine.state() == PredictionState::AwaitingResult {
            let since = *self.awaiting_since.get_or_insert(now);
            self.try_resolve_from_eog(now).await;
            if self.machine.state() == PredictionState::AwaitingResult {
                let intent = self.machine.on_crash_check(Duration::from_secs_f64((now - since).max(0.0)));
                self.act(intent, now).await;
            }
        } else {
            self.awaiting_since = None;
        }

        if retry_create && self.retry_create && self.machine.state() == PredictionState::ChampSelect && self.data.open.is_none() {
            self.do_create(now).await;
        }
        self.flush_pending().await;
        self.refresh_totals(now).await;
        self.check_quiet(now).await;
    }

    /// Whether this prediction still needs its quiet-chat check.
    fn quiet_due(&self) -> bool {
        self.settings.quiet_cancel
            && self.data.open.as_ref().is_some_and(|o| self.quiet_checked.as_deref() != Some(o.id.as_str()))
    }

    /// Once betting has locked, refund the prediction if chat was too quiet.
    /// Only on final totals read after the lock; if Twitch can't be read, the
    /// prediction stays and plays out as normal.
    async fn check_quiet(&mut self, now: f64) {
        if !self.quiet_due() {
            return;
        }
        let Some(open) = &self.data.open else { return };
        let settled = open.opened_at + open.window_secs as f64 + LOCK_SETTLE_SECS;
        if now < settled || self.totals_ok_at < settled {
            return;
        }
        let id = open.id.clone();
        self.quiet_checked = Some(id.clone());
        let Some(t) = self.totals_for(&id) else { return };
        if !is_quiet(&t, self.settings.quiet_min) {
            return;
        }
        let people: u64 = t.iter().map(|o| o.users).sum();
        crate::log!("[bot] chat was quiet ({people} predicted); refunding");
        if self.machine.on_quiet_cancel().is_none() {
            return;
        }
        let Some(open) = self.data.open.take() else { return };
        let (_, note) = refund_words(CancelReason::Quiet);
        self.queue_end(open, JobKind::Cancel { reason: "Quiet".into() }, "refund", Some(note), now);
        // No result card: the overlay just goes back to waiting for the next
        // game, so a quiet chat isn't put on show.
        self.show(Shown::Skipped("Chat was quiet, so that prediction was refunded.".into()), now, 5400.0);
        self.flush_pending().await;
    }

    /// Ask Twitch how chat is betting. Purely informational: a failure here
    /// never affects opening, resolving or refunding.
    async fn refresh_totals(&mut self, now: f64) {
        let Some(open) = &self.data.open else { return };
        let betting = now < open.opened_at + open.window_secs as f64 + 5.0;
        // The quiet-chat check needs the final totals soon after the lock.
        let fast = betting || (self.quiet_due() && self.totals_ok_at < open.opened_at + open.window_secs as f64 + LOCK_SETTLE_SECS);
        let every = if fast { TOTALS_LIVE_SECS } else { TOTALS_LOCKED_SECS };
        if now - self.totals_at < every || !self.twitch_ready() {
            return;
        }
        self.totals_at = now;
        let id = open.id.clone();
        let tw = self.twitch.as_mut().expect("checked by twitch_ready");
        match tw.totals(&id).await {
            Ok(t) if !t.is_empty() => {
                if self.totals.as_ref().is_some_and(|(tid, _)| *tid != id) {
                    self.series.clear();
                }
                if let Some(share) = win_share(&t, &open_first(&self.data.open)) {
                    if betting && self.series.last() != Some(&share) {
                        self.series.push(share);
                        if self.series.len() > SERIES_MAX {
                            self.series.remove(0);
                        }
                    }
                }
                self.totals = Some((id, t));
                self.totals_ok_at = now;
            }
            Ok(_) => {}
            Err(e) => {
                if e.status == 401 {
                    self.auth_failed = true;
                }
                crate::log!("[twitch] could not read prediction totals: {e}");
            }
        }
    }

    fn totals_for(&self, id: &str) -> Option<Vec<OutcomeTotal>> {
        self.totals.as_ref().filter(|(tid, _)| tid == id).map(|(_, t)| t.clone())
    }

    /// Current phase, or None when it can't be read this tick.
    async fn read_phase(&mut self) -> Option<String> {
        if !self.connected {
            if !self.league.discover().await {
                // The client is gone. If a game was live, report None so the
                // crash timeout can refund instead of leaving points locked.
                if matches!(self.last_phase.as_deref(), Some(p) if p != "None") {
                    crate::log!("[lol] League client closed");
                    return Some("None".into());
                }
                // At startup with a leftover prediction we wait for the client
                // rather than refund: the streamer may reconnect into that game.
                return None;
            }
            self.connected = true;
            crate::log!("[lol] connected to the League client");
        }
        match self.league.phase().await {
            Ok(p) => Some(p),
            Err(e) => {
                // A blip, or the client restarted with new credentials.
                crate::log!("[lol] lost connection to the client ({e})");
                self.connected = false;
                self.league.disconnect();
                None
            }
        }
    }

    async fn on_phase(&mut self, phase_str: &str, now: f64) {
        let phase = GameflowPhase::from_lcu_str(phase_str);
        if matches!(phase, GameflowPhase::None | GameflowPhase::Lobby | GameflowPhase::Matchmaking)
            && matches!(self.shown, Shown::Skipped(_))
        {
            self.shown = Shown::Nothing;
        }

        // The skipped game started, so the skip is spent; a dodge keeps it.
        if self.skipping && matches!(phase, GameflowPhase::GameStart | GameflowPhase::InProgress) {
            self.skipping = false;
            self.data.skip_next = false;
            self.persist();
        }

        if phase == GameflowPhase::ChampSelect {
            if self.settings.paused {
                crate::log!("[bot] paused; no prediction this game");
                self.show(Shown::Skipped("Predictions are paused.".into()), now, 5400.0);
                return;
            }
            if self.data.skip_next {
                if !self.skipping {
                    crate::log!("[bot] skipping this game, as asked");
                }
                self.skipping = true;
                self.show(Shown::Skipped("Skipping this game, as you asked.".into()), now, 5400.0);
                return;
            }
            if !self.twitch_ready() {
                crate::log!("[bot] Twitch isn't connected; no prediction this game");
                self.show(Shown::Skipped("Twitch isn't connected.".into()), now, 5400.0);
                return;
            }
            match self.league.session().await {
                Ok(s) => {
                    self.current_queue = queue_name(&s);
                    if let QueueGateDecision::Skip(reason) = queue_gate(&s, &self.settings.machine()) {
                        crate::log!("[bot] no prediction for this game: {reason}");
                        self.show(Shown::Skipped(skip_words(&reason)), now, 5400.0);
                        return; // never arm the machine for this game
                    }
                }
                Err(e) => {
                    self.current_queue = "League game".into();
                    crate::log!("[bot] queue info unavailable, creating anyway ({e})");
                }
            }
        }

        let intent = self.machine.on_phase(phase, &self.settings.machine());
        self.act(intent, now).await;
        if self.machine.state() == PredictionState::AwaitingResult {
            self.try_resolve_from_eog(now).await;
        }
    }

    async fn try_resolve_from_eog(&mut self, now: f64) {
        if !self.connected {
            return;
        }
        if let Ok(eog) = self.league.eog().await {
            self.score = eog.local_score();
            let intent = self.machine.on_eog(&eog);
            self.act(intent, now).await;
        } // not ready yet: the next tick retries until the crash timeout
    }

    async fn reconcile_on_start(&mut self, phase: &str, now: f64) {
        crate::log!("[bot] a prediction was left open last time; client phase is {phase}");
        let open = self.data.open.as_ref().map(|_| OpenPrediction::default());
        match reconcile(open, GameflowPhase::from_lcu_str(phase)) {
            ReconcileDecision::StartIdle => {}
            ReconcileDecision::Adopt { state } => {
                self.machine = PredictionMachine::with_state(self.settings.machine(), state);
            }
            ReconcileDecision::Emit { intent, .. } => {
                // Nothing left to track; just refund it.
                self.machine = PredictionMachine::with_state(self.settings.machine(), PredictionState::Idle);
                self.act(Some(intent), now).await;
            }
        }
    }

    async fn act(&mut self, intent: Option<PredictionIntent>, now: f64) {
        match intent {
            None => {}
            Some(PredictionIntent::CreatePrediction) => {
                if let Some(old) = self.data.open.take() {
                    // The previous game never produced a result: refund it first.
                    self.queue_end(old, JobKind::Cancel { reason: "superseded".into() }, "refund", Some("No result"), now);
                }
                self.do_create(now).await;
            }
            Some(PredictionIntent::ResolvePrediction { outcome }) => {
                let Some(open) = self.data.open.take() else { return };
                // `win` means the first choice pays: Win, or Yes for a stat bet.
                let mut stat = None;
                let win = if open.bet.is_stat() {
                    match self.score {
                        Some((k, d)) => {
                            stat = match open.bet {
                                Bet::Kills { n } => Some([k, u32::from(n)]),
                                Bet::Deaths { n } => Some([d, u32::from(n)]),
                                Bet::Win => None,
                            };
                            open.bet.yes(k, d).unwrap_or(false)
                        }
                        None => {
                            // Never guess: a wrong payout can't be undone, a refund is fair.
                            let what = if matches!(open.bet, Bet::Kills { .. }) { "kills" } else { "deaths" };
                            self.queue_end(open, JobKind::Cancel { reason: "no score".into() }, "refund", Some("No stats"), now);
                            self.show(Shown::Refunded(format!("Your {what} couldn't be read.")), now, RESULT_SECS);
                            return;
                        }
                    }
                } else {
                    outcome == Outcome::Win
                };
                let want = open.choices()[usize::from(!win)].clone();
                match winning_outcome_id(&open.outcomes, &want) {
                    Some(w) => {
                        self.queue_end(open, JobKind::Resolve { winning_outcome_id: w, win }, if win { "win" } else { "loss" }, None, now);
                        self.ended_stat = stat;
                        self.show(if win { Shown::Won } else { Shown::Lost }, now, RESULT_SECS);
                    }
                    None => {
                        self.queue_end(open, JobKind::Cancel { reason: "no matching outcome".into() }, "refund", Some("No result"), now);
                        self.show(Shown::Refunded("The game result couldn't be matched.".into()), now, RESULT_SECS);
                    }
                }
            }
            Some(PredictionIntent::CancelPrediction { reason }) => {
                // e.g. a dodge before the create ever succeeded: nothing to refund.
                let Some(open) = self.data.open.take() else { return };
                let (sentence, note) = refund_words(reason);
                self.queue_end(open, JobKind::Cancel { reason: format!("{reason:?}") }, "refund", Some(note), now);
                self.show(Shown::Refunded(sentence.into()), now, RESULT_SECS);
            }
        }
    }

    fn queue_end(&mut self, open: Open, kind: JobKind, result: &str, note: Option<&str>, now: f64) {
        let totals = self.totals_for(&open.id);
        self.totals = None;
        self.ended_totals = totals.clone();
        self.ended_series = std::mem::take(&mut self.series);
        let sum = |f: fn(&OutcomeTotal) -> u64| totals.as_ref().map(|t| t.iter().map(f).sum::<u64>());
        // Stat bets name their question in Recent games ("Will I get 10+ kills?").
        let question = open.bet.is_stat().then(|| open.title.clone());
        self.ended_title = question.clone();
        self.ended_labels = Some(open.choices());
        self.ended_stat = None;
        self.data.pending.push(Job { id: open.id, kind });
        self.data.history.insert(
            0,
            HistoryEntry {
                result: result.into(),
                queue: open.queue,
                at: (now * 1000.0) as u64,
                note: note.map(str::to_string),
                viewers: sum(|o| o.users),
                points: sum(|o| o.points),
                question,
            },
        );
        prune_history(&mut self.data.history, (now * 1000.0) as u64);
        self.data.open = None;
        self.persist();
    }

    async fn do_create(&mut self, now: f64) {
        self.retry_create = false;
        let bet = if self.settings.surprise { self.settings.bet.surprise(roll()) } else { self.settings.bet };
        let title = bet.title(&self.settings.title);
        let window = self.settings.window_secs;
        let ready = self.twitch_ready();
        let Some(tw) = self.twitch.as_mut().filter(|_| ready) else {
            // Signed out mid-session: no network calls, but if the streamer
            // reconnects while still in champ select, the create goes out then.
            self.retry_create = true;
            return;
        };
        let choices = self.settings.choices_for(bet);
        let answers: Vec<&str> = choices.iter().map(String::as_str).collect();
        match tw.create(&title, &answers, window).await {
            Ok(c) => {
                self.score = None;
                self.data.open = Some(Open {
                    id: c.id,
                    outcomes: c.outcomes,
                    title,
                    queue: self.current_queue.clone(),
                    opened_at: now,
                    window_secs: window,
                    bet,
                    choices: Some(choices.clone()),
                });
                self.shown = Shown::Nothing;
                self.totals_at = f64::NEG_INFINITY; // read the first bets on the next tick
                self.persist();
                self.machine.on_create_result(CreateResult::Created);
                crate::log!("[twitch] prediction opened ({window}s to predict)");
            }
            Err(e) if is_active_prediction_conflict(&e) => {
                self.machine.on_create_result(CreateResult::Conflict);
                crate::log!("[twitch] a prediction is already running on the channel; skipping this game");
            }
            Err(e) => {
                if e.status == 401 {
                    self.auth_failed = true;
                }
                self.machine.on_create_result(CreateResult::Failed);
                self.retry_create = true;
                crate::log!("[twitch] create failed, will retry: {e}");
            }
        }
    }

    async fn flush_pending(&mut self) {
        if self.data.pending.is_empty() || !self.twitch_ready() {
            return;
        }
        let jobs = std::mem::take(&mut self.data.pending);
        let mut left = Vec::new();
        let tw = self.twitch.as_mut().expect("checked by twitch_ready");
        for job in jobs {
            let res = match &job.kind {
                JobKind::Resolve { winning_outcome_id, .. } => tw.resolve(&job.id, winning_outcome_id).await,
                JobKind::Cancel { .. } => tw.cancel(&job.id).await,
            };
            match res {
                Ok(()) => crate::log!("[twitch] prediction ended: {:?}", job.kind),
                // 400/404: already ended (e.g. by hand on Twitch). Nothing left to do.
                Err(e) if e.status == 400 || e.status == 404 => {
                    crate::log!("[twitch] prediction was already ended elsewhere ({})", e.status)
                }
                Err(e) => {
                    if e.status == 401 {
                        self.auth_failed = true;
                    }
                    crate::log!("[twitch] could not end prediction, will retry: {e}");
                    left.push(job);
                }
            }
        }
        self.data.pending = left;
        self.persist();
    }

    /// The streamer held "refund". Returns false if nothing of ours is open.
    pub async fn manual_cancel(&mut self, now: f64) -> bool {
        let Some(open) = self.data.open.take() else { return false };
        self.machine.on_manual_cancel();
        self.needs_reconcile = false;
        let (sentence, note) = refund_words(CancelReason::Manual);
        self.queue_end(open, JobKind::Cancel { reason: "Manual".into() }, "refund", Some(note), now);
        self.show(Shown::Refunded(sentence.into()), now, RESULT_SECS);
        self.flush_pending().await;
        true
    }

    /// What the status card should show right now.
    pub fn view(&self, now: f64) -> PredictionView {
        if let Some(o) = &self.data.open {
            let bets = self.totals_for(&o.id);
            if self.machine.state() == PredictionState::AwaitingResult {
                return PredictionView { title: Some(o.title.clone()), labels: Some(o.choices()), ..PredictionView::plain("awaiting") }.with(bets).in_queue(&o.queue).line(&self.series);
            }
            let closes = o.opened_at + o.window_secs as f64;
            if now < closes {
                return PredictionView {
                    state: "open",
                    closes_at: Some((closes * 1000.0) as u64),
                    window_secs: Some(o.window_secs),
                    title: Some(o.title.clone()),
                    reason: None,
                    outcomes: bets,
                    queue: Some(o.queue.clone()),
                    series: None,
                    labels: Some(o.choices()),
                    stat: None,
                }
                .line(&self.series);
            }
            return PredictionView { title: Some(o.title.clone()), labels: Some(o.choices()), ..PredictionView::plain("locked") }.with(bets).in_queue(&o.queue).line(&self.series);
        }
        if self.machine.state() == PredictionState::ManualActive && !matches!(self.shown, Shown::Skipped(_)) {
            return PredictionView::plain("manual");
        }
        if now < self.shown_until {
            match &self.shown {
                Shown::Won | Shown::Lost => {
                    let state = if self.shown == Shown::Won { "won" } else { "lost" };
                    let mut v = PredictionView::plain(state).with(self.ended_totals.clone()).line(&self.ended_series);
                    v.title = self.ended_title.clone();
                    v.labels = self.ended_labels.clone();
                    v.stat = self.ended_stat;
                    return v;
                }
                Shown::Refunded(r) => {
                    let mut v = PredictionView::because("refunded", r).with(self.ended_totals.clone()).line(&self.ended_series);
                    v.labels = self.ended_labels.clone();
                    return v;
                }
                Shown::Skipped(r) => return PredictionView::because("skipped", r),
                Shown::Nothing => {}
            }
        }
        PredictionView::plain("idle")
    }
}

// ================================================================= tests ===

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prediction::{EogPlayer, EogPlayerStats, EogTeam};
    use crate::twitch::{Created, HelixError};
    use std::sync::{Arc, Mutex};

    // --- fakes ---------------------------------------------------------

    struct Lol {
        running: bool,
        phase: String,
        session: GameflowSession,
        eog: Option<EogStatsBlock>,
    }

    #[derive(Clone)]
    struct FakeLeague(Arc<Mutex<Lol>>);

    impl League for FakeLeague {
        async fn discover(&mut self) -> bool {
            self.0.lock().unwrap().running
        }
        fn disconnect(&mut self) {}
        async fn phase(&self) -> Result<String, String> {
            let l = self.0.lock().unwrap();
            if l.running { Ok(l.phase.clone()) } else { Err("ECONNREFUSED".into()) }
        }
        async fn session(&self) -> Result<GameflowSession, String> {
            Ok(self.0.lock().unwrap().session.clone())
        }
        async fn eog(&self) -> Result<EogStatsBlock, String> {
            self.0.lock().unwrap().eog.clone().ok_or("404".into())
        }
    }

    #[derive(Default)]
    struct Tw {
        calls: Vec<String>,
        fail_next: Option<HelixError>,
        n: u32,
        /// People on [Win, Lose]; unset means a busy chat (15 and 9).
        users: Option<[u64; 2]>,
    }

    #[derive(Clone, Default)]
    struct FakeTwitch(Arc<Mutex<Tw>>);

    impl FakeTwitch {
        fn take_fail(&self) -> Result<(), HelixError> {
            match self.0.lock().unwrap().fail_next.take() {
                Some(e) => Err(e),
                None => Ok(()),
            }
        }
        fn calls(&self) -> Vec<String> {
            self.0.lock().unwrap().calls.clone()
        }
        fn set_users(&self, users: [u64; 2]) {
            self.0.lock().unwrap().users = Some(users);
        }
        fn fail_next(&self, status: u16, msg: &str) {
            self.0.lock().unwrap().fail_next = Some(HelixError { status, message: msg.into() });
        }
    }

    impl PredictionApi for FakeTwitch {
        async fn create(&mut self, title: &str, outcomes: &[&str], window_secs: u32) -> Result<Created, HelixError> {
            self.take_fail()?;
            let mut t = self.0.lock().unwrap();
            t.n += 1;
            let id = format!("p{}", t.n);
            t.calls.push(format!("create {id} {title} {window_secs}"));
            Ok(Created {
                outcomes: outcomes
                    .iter()
                    .map(|o| OutcomeRef { id: format!("{id}-{}", o.to_lowercase()), title: o.to_string() })
                    .collect(),
                id,
            })
        }
        async fn resolve(&mut self, id: &str, w: &str) -> Result<(), HelixError> {
            self.take_fail()?;
            self.0.lock().unwrap().calls.push(format!("resolve {id} {w}"));
            Ok(())
        }
        async fn cancel(&mut self, id: &str) -> Result<(), HelixError> {
            self.take_fail()?;
            self.0.lock().unwrap().calls.push(format!("cancel {id}"));
            Ok(())
        }
        // Not recorded in `calls`: it's read-only and runs every few ticks.
        async fn totals(&mut self, _id: &str) -> Result<Vec<OutcomeTotal>, HelixError> {
            let ([win, lose], [wp, lp]) = match self.0.lock().unwrap().users {
                Some(u) => (u, [u[0] * 100, u[1] * 100]),
                None => ([15, 9], [14200, 8700]),
            };
            Ok(vec![
                OutcomeTotal { title: "Win".into(), users: win, points: wp },
                OutcomeTotal { title: "Lose".into(), users: lose, points: lp },
            ])
        }
    }

    fn ranked() -> GameflowSession {
        serde_json::from_str(r#"{"gameData":{"queue":{"id":420,"gameMode":"CLASSIC","category":"PvP"},"isCustomGame":false}}"#).unwrap()
    }

    fn won(remake: bool) -> EogStatsBlock {
        EogStatsBlock {
            game_ended_in_early_surrender: remake,
            queue_type: "RANKED_SOLO_5x5".into(),
            teams: vec![
                EogTeam { is_player_team: true, is_winning_team: true },
                EogTeam { is_player_team: false, is_winning_team: false },
            ],
            local_player: None,
        }
    }

    /// A won game whose end-of-game stats carry your (kills, deaths).
    fn won_with(score: Option<(u32, u32)>) -> EogStatsBlock {
        EogStatsBlock {
            local_player: score.map(|(k, d)| EogPlayer { stats: EogPlayerStats { kills: Some(k), deaths: Some(d) } }),
            ..won(false)
        }
    }

    struct World {
        lol: Arc<Mutex<Lol>>,
        tw: FakeTwitch,
        bot: Bot<FakeLeague, FakeTwitch>,
        saved: Arc<Mutex<Persisted>>,
        now: f64,
    }

    impl World {
        fn new() -> Self {
            Self::with_store(Arc::new(Mutex::new(Persisted::default())))
        }
        fn with_store(saved: Arc<Mutex<Persisted>>) -> Self {
            let lol = Arc::new(Mutex::new(Lol { running: true, phase: "None".into(), session: ranked(), eog: None }));
            let tw = FakeTwitch::default();
            let sink = saved.clone();
            let initial = saved.lock().unwrap().clone();
            let settings = AppSettings { title: "Will I win?".into(), window_secs: 300, ..Default::default() };
            let bot = Bot::new(
                FakeLeague(lol.clone()),
                Some(tw.clone()),
                settings,
                initial,
                Box::new(move |p| *sink.lock().unwrap() = p.clone()),
            );
            Self { lol, tw, bot, saved, now: 1000.0 }
        }
        async fn step(&mut self, phase: Option<&str>, secs: f64) {
            if let Some(p) = phase {
                self.lol.lock().unwrap().phase = p.into();
            }
            self.now += secs;
            self.bot.tick(self.now).await;
        }
        async fn go(&mut self, phase: &str) {
            self.step(Some(phase), 2.0).await;
        }
        fn eog(&self, e: EogStatsBlock) {
            self.lol.lock().unwrap().eog = Some(e);
        }
        fn saved(&self) -> Persisted {
            self.saved.lock().unwrap().clone()
        }
    }

    const CREATE_P1: &str = "create p1 Will I win? 300";

    // --- scenarios (mirrors the original JavaScript suite) ----------------

    #[tokio::test]
    async fn ranked_win_opens_in_champ_select_and_resolves_win() {
        let mut w = World::new();
        w.go("Lobby").await;
        w.go("ChampSelect").await;
        assert_eq!(w.tw.calls(), vec![CREATE_P1]);
        assert_eq!(w.saved().open.unwrap().id, "p1");
        assert_eq!(w.bot.view(w.now).state, "open");
        w.go("InProgress").await;
        w.go("WaitingForStats").await; // stats not ready yet
        assert_eq!(w.tw.calls().len(), 1);
        assert_eq!(w.bot.view(w.now).state, "awaiting");
        w.eog(won(false));
        w.step(None, 2.0).await;
        assert_eq!(w.tw.calls()[1], "resolve p1 p1-win");
        let saved = w.saved();
        assert!(saved.open.is_none() && saved.pending.is_empty());
        assert_eq!(saved.history[0].result, "win");
        assert_eq!(saved.history[0].queue, "Ranked Solo/Duo");
        assert_eq!(w.bot.view(w.now).state, "won");
        assert_eq!(w.bot.view(w.now + RESULT_SECS + 1.0).state, "idle");
    }

    #[test]
    fn history_keeps_a_week_and_at_most_fifty() {
        let day = 24 * 60 * 60 * 1000;
        let now = 100 * day;
        let game = |at| HistoryEntry { result: "win".into(), queue: "q".into(), at, note: None, viewers: None, points: None, question: None };
        let mut h = vec![game(now - day), game(now - 7 * day), game(now - 7 * day - 1), game(now - 30 * day)];
        prune_history(&mut h, now);
        assert_eq!(h.iter().map(|g| g.at).collect::<Vec<_>>(), [now - day, now - 7 * day]);
        let mut many = (0..60).map(|i| game(now - i)).collect::<Vec<_>>();
        prune_history(&mut many, now);
        assert_eq!(many.len(), 50);
        assert_eq!(many[0].at, now);
    }

    #[tokio::test]
    async fn bet_totals_show_live_and_land_in_the_result_and_history() {
        let mut w = World::new();
        w.go("ChampSelect").await; // created, then the first totals read in the same tick
        let live = w.bot.view(w.now).outcomes.expect("totals while open");
        assert_eq!((live[0].title.as_str(), live[0].points), ("Win", 14200));
        w.go("InProgress").await;
        w.eog(won(false));
        w.go("EndOfGame").await;
        let v = w.bot.view(w.now);
        assert_eq!(v.state, "won");
        assert_eq!(v.outcomes.map(|o| o.len()), Some(2));
        let h = &w.saved().history[0];
        assert_eq!((h.viewers, h.points), (Some(24), Some(22900)));
    }

    // --- refund if chat is quiet ----------------------------------------

    fn quiet_world(users: [u64; 2], min: u32) -> World {
        let mut w = World::new();
        w.bot.settings.quiet_cancel = true;
        w.bot.settings.quiet_min = min;
        w.tw.set_users(users);
        w
    }

    #[test]
    fn quiet_means_too_few_people_or_an_empty_side() {
        let t = |win, lose| vec![
            OutcomeTotal { title: "Win".into(), users: win, points: 0 },
            OutcomeTotal { title: "Lose".into(), users: lose, points: 0 },
        ];
        assert!(is_quiet(&t(0, 0), 1));
        assert!(is_quiet(&t(5, 0), 2));
        assert!(is_quiet(&t(0, 5), 2));
        assert!(is_quiet(&t(1, 1), 3));
        assert!(!is_quiet(&t(1, 1), 2));
        assert!(!is_quiet(&t(15, 9), 10));
        assert!(is_quiet(&[], 1));
    }

    #[tokio::test]
    async fn one_sided_chat_is_refunded_once_betting_locks_and_shows_no_result() {
        let mut w = quiet_world([4, 0], 2);
        w.go("ChampSelect").await;
        w.step(Some("InProgress"), 200.0).await; // still open: keep it
        assert_eq!(w.tw.calls(), vec![CREATE_P1]);
        w.step(None, 110.0).await; // past the lock: final totals, then refund
        assert_eq!(w.tw.calls(), vec![CREATE_P1, "cancel p1"]);
        let saved = w.saved();
        assert!(saved.open.is_none() && saved.pending.is_empty());
        assert_eq!((saved.history[0].result.as_str(), saved.history[0].note.as_deref()), ("refund", Some("Quiet chat")));
        // The overlay maps "skipped" to its waiting card: no REFUNDED on stream.
        assert_eq!(w.bot.view(w.now).state, "skipped");
        // The game plays out with nothing left to resolve.
        w.eog(won(false));
        w.go("EndOfGame").await;
        w.go("None").await;
        assert_eq!(w.tw.calls().len(), 2);
        // The next game opens a prediction as normal.
        w.go("ChampSelect").await;
        assert_eq!(w.tw.calls()[2], "create p2 Will I win? 300");
    }

    #[tokio::test]
    async fn too_few_predictors_is_refunded() {
        let mut w = quiet_world([1, 1], 3);
        w.go("ChampSelect").await;
        w.step(Some("InProgress"), 310.0).await;
        assert_eq!(w.tw.calls(), vec![CREATE_P1, "cancel p1"]);
    }

    #[tokio::test]
    async fn busy_chat_keeps_its_prediction() {
        let mut w = quiet_world([15, 9], 10);
        w.go("ChampSelect").await;
        w.step(Some("InProgress"), 310.0).await;
        w.step(None, 60.0).await;
        assert_eq!(w.tw.calls(), vec![CREATE_P1]);
        w.eog(won(false));
        w.go("EndOfGame").await;
        assert_eq!(w.tw.calls()[1], "resolve p1 p1-win");
    }

    #[tokio::test]
    async fn quiet_refund_is_off_by_default() {
        let mut w = World::new();
        w.tw.set_users([0, 0]);
        w.go("ChampSelect").await;
        w.step(Some("InProgress"), 310.0).await;
        assert_eq!(w.tw.calls(), vec![CREATE_P1]);
    }

    #[tokio::test]
    async fn bets_lock_when_the_window_ends() {
        let mut w = World::new();
        w.go("ChampSelect").await;
        let v = w.bot.view(w.now);
        assert_eq!(v.closes_at, Some(((w.now + 300.0) * 1000.0) as u64));
        assert_eq!(w.bot.view(w.now + 301.0).state, "locked");
    }

    #[tokio::test]
    async fn remake_refunds() {
        let mut w = World::new();
        w.go("ChampSelect").await;
        w.go("InProgress").await;
        w.eog(won(true));
        w.go("EndOfGame").await;
        assert_eq!(w.tw.calls().last().unwrap(), "cancel p1");
        let v = w.bot.view(w.now);
        assert_eq!((v.state, v.reason.as_deref()), ("refunded", Some("The game was a remake.")));
        assert_eq!(w.saved().history[0].note.as_deref(), Some("Remake"));
    }

    #[tokio::test]
    async fn dodge_refunds() {
        let mut w = World::new();
        w.go("ChampSelect").await;
        w.go("Lobby").await;
        assert_eq!(w.tw.calls().last().unwrap(), "cancel p1");
    }

    #[tokio::test]
    async fn aram_gets_no_prediction_at_all() {
        let mut w = World::new();
        w.lol.lock().unwrap().session =
            serde_json::from_str(r#"{"gameData":{"queue":{"id":450,"gameMode":"ARAM"},"isCustomGame":false}}"#).unwrap();
        w.go("ChampSelect").await;
        let v = w.bot.view(w.now);
        assert_eq!((v.state, v.reason.as_deref()), ("skipped", Some("ARAM is turned off in Settings.")));
        w.go("InProgress").await;
        assert!(w.tw.calls().is_empty());
        w.go("Lobby").await;
        assert_eq!(w.bot.view(w.now).state, "idle");
    }

    #[tokio::test]
    async fn league_crashes_and_never_returns_refunds_after_timeout() {
        let mut w = World::new();
        w.go("ChampSelect").await;
        w.go("InProgress").await;
        w.lol.lock().unwrap().running = false;
        w.step(None, 2.0).await; // connection drops
        w.step(None, 2.0).await; // process gone -> synthetic None
        w.step(None, 60.0).await;
        assert_eq!(w.tw.calls().len(), 1, "no refund before the timeout");
        w.step(None, 40.0).await;
        assert_eq!(w.tw.calls().last().unwrap(), "cancel p1");
    }

    #[tokio::test]
    async fn league_crashes_and_reconnects_into_the_same_game_still_resolves() {
        let mut w = World::new();
        w.go("ChampSelect").await;
        w.go("InProgress").await;
        w.lol.lock().unwrap().running = false;
        w.step(None, 2.0).await;
        w.step(None, 2.0).await;
        w.lol.lock().unwrap().running = true;
        w.step(Some("Reconnect"), 60.0).await;
        w.step(Some("InProgress"), 120.0).await; // past the timeout, but the game is live
        assert_eq!(w.tw.calls().len(), 1);
        w.eog(won(false));
        w.go("EndOfGame").await;
        assert_eq!(w.tw.calls().last().unwrap(), "resolve p1 p1-win");
    }

    #[tokio::test]
    async fn streamer_already_has_a_prediction_up_skips_the_game_quietly() {
        let mut w = World::new();
        w.tw.fail_next(400, "The broadcaster already has a prediction that's running");
        w.go("ChampSelect").await;
        assert_eq!(w.bot.view(w.now).state, "manual");
        w.go("InProgress").await;
        w.eog(won(false));
        w.go("EndOfGame").await;
        assert!(w.tw.calls().is_empty());
        w.go("None").await;
        w.go("ChampSelect").await; // next game works normally
        assert_eq!(w.tw.calls(), vec![CREATE_P1]);
    }

    #[tokio::test]
    async fn twitch_hiccup_on_create_is_retried_next_tick() {
        let mut w = World::new();
        w.tw.fail_next(503, "busy");
        w.go("ChampSelect").await;
        assert!(w.tw.calls().is_empty());
        w.step(None, 2.0).await;
        assert!(w.tw.calls()[0].starts_with("create"));
    }

    #[tokio::test]
    async fn twitch_hiccup_on_resolve_is_retried_and_survives_a_restart() {
        let store = Arc::new(Mutex::new(Persisted::default()));
        let mut a = World::with_store(store.clone());
        a.go("ChampSelect").await;
        a.go("InProgress").await;
        a.eog(won(false));
        a.tw.fail_next(500, "oops");
        a.go("EndOfGame").await;
        assert_eq!(store.lock().unwrap().pending.len(), 1);

        // The app restarts; the queued resolve goes out on the first tick.
        let mut b = World::with_store(store.clone());
        b.go("EndOfGame").await;
        assert_eq!(b.tw.calls(), vec!["resolve p1 p1-win"]);
        assert!(store.lock().unwrap().pending.is_empty());
    }

    fn leftover(outcomes: Vec<OutcomeRef>) -> Arc<Mutex<Persisted>> {
        Arc::new(Mutex::new(Persisted {
            open: Some(Open { id: "old".into(), outcomes, title: "t".into(), queue: "Ranked Flex".into(), opened_at: 0.0, window_secs: 60, bet: Bet::Win, choices: None }),
            ..Default::default()
        }))
    }

    #[tokio::test]
    async fn restart_mid_game_adopts_the_open_prediction_and_resolves_it() {
        let store = leftover(vec![
            OutcomeRef { id: "w".into(), title: "Win".into() },
            OutcomeRef { id: "l".into(), title: "Lose".into() },
        ]);
        let mut w = World::with_store(store);
        w.go("InProgress").await;
        assert!(w.tw.calls().is_empty());
        w.eog(won(false));
        w.go("EndOfGame").await;
        assert_eq!(w.tw.calls(), vec!["resolve old w"]);
    }

    #[tokio::test]
    async fn restart_after_the_game_is_gone_refunds_the_leftover() {
        let mut w = World::with_store(leftover(vec![]));
        w.go("Lobby").await;
        assert_eq!(w.tw.calls(), vec!["cancel old"]);
    }

    #[tokio::test]
    async fn next_champ_select_while_last_result_never_came_refunds_old_opens_new() {
        let mut w = World::new();
        w.go("ChampSelect").await;
        w.go("InProgress").await;
        w.go("EndOfGame").await; // stats never arrive
        w.go("ChampSelect").await;
        assert_eq!(w.tw.calls()[1..], ["create p2 Will I win? 300", "cancel p1"]);
    }

    #[tokio::test]
    async fn resolved_by_hand_on_twitch_is_dropped_not_retried_forever() {
        let mut w = World::new();
        w.go("ChampSelect").await;
        w.go("InProgress").await;
        w.eog(won(false));
        w.tw.fail_next(400, "prediction is not active");
        w.go("EndOfGame").await;
        assert!(w.saved().pending.is_empty());
    }

    #[tokio::test]
    async fn hold_to_refund_cancels_the_open_prediction() {
        let mut w = World::new();
        w.go("ChampSelect").await;
        w.go("InProgress").await;
        assert!(w.bot.manual_cancel(w.now).await);
        assert_eq!(w.tw.calls().last().unwrap(), "cancel p1");
        assert_eq!(w.bot.view(w.now).reason.as_deref(), Some("You refunded it."));
        assert!(!w.bot.manual_cancel(w.now).await, "nothing left to refund");
    }

    #[tokio::test]
    async fn expired_sign_in_stops_twitch_calls_until_reconnect() {
        let mut w = World::new();
        w.tw.fail_next(401, "Twitch sign-in expired");
        w.go("ChampSelect").await;
        assert!(w.bot.auth_failed);
        w.step(None, 2.0).await; // must not hammer Twitch while signed out
        assert!(w.tw.calls().is_empty());
        w.bot.auth_failed = false; // streamer reconnected
        w.step(None, 2.0).await;
        assert_eq!(w.tw.calls(), vec![CREATE_P1]);
    }

    #[tokio::test]
    async fn without_twitch_the_game_is_skipped() {
        let mut w = World::new();
        w.bot.twitch = None;
        w.go("ChampSelect").await;
        let v = w.bot.view(w.now);
        assert_eq!((v.state, v.reason.as_deref()), ("skipped", Some("Twitch isn't connected.")));
    }

    // --- kills / deaths bets -------------------------------------------

    fn stat_world(bet: Bet) -> World {
        let mut w = World::new();
        w.bot.settings.bet = bet;
        w
    }

    /// Champ select → game → a won game whose stats carry `score`.
    async fn play_stat_game(w: &mut World, score: Option<(u32, u32)>) {
        w.go("ChampSelect").await;
        w.go("InProgress").await;
        w.step(None, 2.0).await;
        w.eog(won_with(score));
        w.go("EndOfGame").await;
    }

    #[tokio::test]
    async fn kills_bet_pays_yes_when_you_reach_n() {
        let mut w = stat_world(Bet::Kills { n: 10 });
        play_stat_game(&mut w, Some((10, 3))).await;
        let calls = w.tw.calls();
        assert_eq!(calls[0], "create p1 Will I get 10+ kills? 300");
        assert_eq!(calls[1], "resolve p1 p1-yes");
        let h = &w.saved().history[0];
        assert_eq!((h.result.as_str(), h.question.as_deref()), ("win", Some("Will I get 10+ kills?")));
        let v = w.bot.view(w.now);
        assert_eq!((v.state, v.title.as_deref()), ("won", Some("Will I get 10+ kills?")));
        assert_eq!(v.stat, Some([10, 10]));
    }

    #[tokio::test]
    async fn kills_bet_pays_no_below_n_even_when_you_win_the_game() {
        let mut w = stat_world(Bet::Kills { n: 10 });
        play_stat_game(&mut w, Some((9, 0))).await;
        assert_eq!(w.tw.calls()[1], "resolve p1 p1-no");
        assert_eq!(w.saved().history[0].result, "loss");
        assert_eq!(w.bot.view(w.now).stat, Some([9, 10]));
    }

    #[tokio::test]
    async fn deaths_bet_reads_deaths() {
        let mut w = stat_world(Bet::Deaths { n: 5 });
        play_stat_game(&mut w, Some((0, 6))).await;
        assert_eq!(w.tw.calls()[0], "create p1 Will I die 5+ times? 300");
        assert_eq!(w.tw.calls()[1], "resolve p1 p1-yes");
        assert_eq!(w.bot.view(w.now).stat, Some([6, 5]));
    }

    #[tokio::test]
    async fn stat_bet_refunds_on_a_remake() {
        let mut w = stat_world(Bet::Kills { n: 3 });
        w.go("ChampSelect").await;
        w.go("InProgress").await;
        w.step(None, 2.0).await;
        w.eog(EogStatsBlock { game_ended_in_early_surrender: true, ..won_with(Some((5, 0))) });
        w.go("EndOfGame").await;
        assert_eq!(w.tw.calls()[1], "cancel p1");
        assert_eq!(w.saved().history[0].result, "refund");
    }

    #[tokio::test]
    async fn stat_bet_refunds_when_the_score_cant_be_read() {
        let mut w = stat_world(Bet::Kills { n: 3 });
        play_stat_game(&mut w, None).await;
        assert_eq!(w.tw.calls()[1], "cancel p1");
        let h = &w.saved().history[0];
        assert_eq!((h.result.as_str(), h.note.as_deref()), ("refund", Some("No stats")));
        assert_eq!(w.bot.view(w.now).reason.as_deref(), Some("Your kills couldn't be read."));
    }

    #[tokio::test]
    async fn stat_bet_uses_the_end_of_game_stats_from_the_real_client() {
        // The localPlayer part of a real ranked block (2026-12-05), trimmed.
        let block: EogStatsBlock = serde_json::from_str(
            r#"{"gameEndedInEarlySurrender":false,"queueType":"RANKED_SOLO_5x5",
                "teams":[{"isPlayerTeam":true,"isWinningTeam":false},{"isPlayerTeam":false,"isWinningTeam":true}],
                "localPlayer":{"championId":1,"stats":{"CHAMPIONS_KILLED":2,"NUM_DEATHS":7,"ASSISTS":2}}}"#,
        )
        .unwrap();
        assert_eq!(block.local_score(), Some((2, 7)));
        let mut w = stat_world(Bet::Deaths { n: 5 });
        w.go("ChampSelect").await;
        w.go("InProgress").await;
        w.eog(block);
        w.go("EndOfGame").await;
        assert_eq!(w.tw.calls()[1], "resolve p1 p1-yes"); // lost the game, but died 7 times
    }

    // --- pause and custom answers -------------------------------------

    #[tokio::test]
    async fn paused_opens_nothing_and_says_so() {
        let mut w = World::new();
        w.bot.settings.paused = true;
        w.go("ChampSelect").await;
        assert!(w.tw.calls().is_empty());
        let v = w.bot.view(w.now);
        assert_eq!((v.state, v.reason.as_deref()), ("skipped", Some("Predictions are paused.")));
    }

    #[tokio::test]
    async fn skip_this_game_skips_one_game_and_survives_a_dodge() {
        let mut w = World::new();
        w.bot.set_skip_next(true);
        w.go("ChampSelect").await;
        assert!(w.tw.calls().is_empty());
        let v = w.bot.view(w.now);
        assert_eq!((v.state, v.reason.as_deref()), ("skipped", Some("Skipping this game, as you asked.")));
        // A dodge: the skip waits for a game that really starts.
        w.go("Lobby").await;
        w.go("ChampSelect").await;
        assert!(w.tw.calls().is_empty());
        w.go("InProgress").await;
        assert!(!w.saved().skip_next);
        w.go("EndOfGame").await;
        w.go("Lobby").await;
        // The next game is back to normal.
        w.go("ChampSelect").await;
        assert_eq!(w.tw.calls().len(), 1);
    }

    #[test]
    fn surprise_picks_each_question_and_keeps_the_number() {
        let b = Bet::Kills { n: 15 };
        assert_eq!([0, 1, 2].map(|r| b.surprise(r)), [Bet::Win, Bet::Kills { n: 15 }, Bet::Deaths { n: 5 }]);
        assert_eq!(Bet::Win.surprise(4), Bet::Kills { n: 10 });
    }

    #[tokio::test]
    async fn custom_answers_are_offered_and_paid_by_title() {
        let mut w = World::new();
        w.bot.settings.labels = ["Dub".into(), "Throw".into()];
        w.go("ChampSelect").await;
        w.go("InProgress").await;
        // The streamer renames the answers mid-game: this prediction keeps its own.
        w.bot.settings.labels = ["Yes".into(), "Nope".into()];
        w.eog(won(false));
        w.go("EndOfGame").await;
        assert_eq!(w.tw.calls()[1], "resolve p1 p1-dub");
        assert_eq!(w.bot.view(w.now).labels, Some(["Dub".to_string(), "Throw".to_string()]));
    }

    #[test]
    fn answer_labels_are_trimmed_capped_and_never_equal() {
        let mut s = AppSettings { labels: ["  Dub  ".into(), "x".repeat(40)], ..AppSettings::default() };
        s = s.sanitized();
        assert_eq!(s.labels[0], "Dub");
        assert_eq!(s.labels[1].chars().count(), crate::store::LABEL_MAX);
        let same = AppSettings { labels: ["win".into(), "WIN".into()], ..AppSettings::default() }.sanitized();
        assert_eq!(same.labels, AppSettings::default().labels);
        let stat = AppSettings { bet: Bet::Kills { n: 3 }, labels: ["Dub".into(), "Throw".into()], ..AppSettings::default() };
        assert_eq!(stat.choices(), ["Yes".to_string(), "No".to_string()]);
    }

    #[tokio::test]
    async fn a_saved_win_prediction_without_a_bet_field_still_loads() {
        let o: Open = serde_json::from_str(
            r#"{"id":"p1","outcomes":[],"title":"t","queue":"q","openedAt":1.0,"windowSecs":60}"#,
        )
        .unwrap();
        assert_eq!(o.bet, Bet::Win);
    }
}
