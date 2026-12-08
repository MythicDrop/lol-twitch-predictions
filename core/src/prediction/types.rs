//! Supporting types for the prediction state machine.
//!
//! Three groups live here:
//!   1. [`GameflowPhase`] — a typed view of the LCU `lol-gameflow` phase strings,
//!      so the machine matches on an enum instead of stringly-typed phases.
//!   2. [`EogStatsBlock`] / [`EogTeam`] — serde mirrors of the validated subset
//!      of `/lol-end-of-game/v1/eog-stats-block` (see live-validation note
//!      2026-05-31). Field renames are authoritative; do not "tidy" them.
//!   3. [`Settings`] / [`Outcome`] / [`CancelReason`] / [`PredictionIntent`] —
//!      the inputs and outputs of the decision logic.

use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// LCU gameflow phases, in the real observed order (validated 2026-05-31):
/// `None → Lobby → Matchmaking → ReadyCheck → ChampSelect → GameStart →
///  InProgress → WaitingForStats → PreEndOfGame → EndOfGame → None`.
///
/// We keep `Reconnect` and `TerminatedInError` because the live client can emit
/// them, and an unknown phase string maps to [`GameflowPhase::Unknown`] rather
/// than panicking — the machine treats unknowns as no-ops.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameflowPhase {
    None,
    Lobby,
    Matchmaking,
    ReadyCheck,
    ChampSelect,
    GameStart,
    InProgress,
    Reconnect,
    WaitingForStats,
    PreEndOfGame,
    EndOfGame,
    /// Custom (non-matchmade) game lobby/flow. Never trigger a prediction.
    Custom,
    TerminatedInError,
    /// Any phase string we don't recognise — treated as a no-op transition.
    Unknown,
}

impl GameflowPhase {
    /// Parse from the bare LCU phase string (the value carried in the
    /// gameflow-phase WebSocket event / HTTP endpoint). Unrecognised strings
    /// become [`GameflowPhase::Unknown`] — never an error, never a panic.
    pub fn from_lcu_str(s: &str) -> Self {
        match s {
            "None" => Self::None,
            "Lobby" => Self::Lobby,
            "Matchmaking" => Self::Matchmaking,
            "ReadyCheck" => Self::ReadyCheck,
            "ChampSelect" => Self::ChampSelect,
            "GameStart" => Self::GameStart,
            "InProgress" => Self::InProgress,
            "Reconnect" => Self::Reconnect,
            "WaitingForStats" => Self::WaitingForStats,
            "PreEndOfGame" => Self::PreEndOfGame,
            "EndOfGame" => Self::EndOfGame,
            // The LCU reports custom games as a distinct lobby/gameMode rather
            // than a top-level phase, but we model it so callers that resolve
            // customs into this enum get the right no-create behaviour.
            "Custom" => Self::Custom,
            "TerminatedInError" => Self::TerminatedInError,
            _ => Self::Unknown,
        }
    }
}

impl FromStr for GameflowPhase {
    type Err = std::convert::Infallible;

    /// Infallible — unknown strings parse to [`GameflowPhase::Unknown`].
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self::from_lcu_str(s))
    }
}

/// The well-known ARAM queue id. ARAM games arrive with `queueType == "ARAM"`
/// (the EOG `queueId` field is empty), so we filter on the queue type string,
/// but keep the id as the canonical constant for callers that have it.
pub const ARAM_QUEUE_ID: i64 = 450;

/// EOG `queueType` value for ARAM (Howling Abyss). The EOG block's numeric
/// `queueId` is empty in the validated capture, so this string is the signal.
pub const ARAM_QUEUE_TYPE: &str = "ARAM";

/// EOG `queueType` value for a custom (non-matchmade) game.
pub const CUSTOM_QUEUE_TYPE: &str = "PRACTICETOOL";

/// A team's slice of the end-of-game stats block.
///
/// Only the two fields the resolve logic needs are modelled; the real block
/// carries far more. `#[serde(rename_all = "camelCase")]` maps LCU's
/// `isPlayerTeam` / `isWinningTeam` onto idiomatic snake_case fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EogTeam {
    /// True for the team the local summoner (the streamer) is on.
    pub is_player_team: bool,
    /// True if this team won the game.
    pub is_winning_team: bool,
}

/// The validated subset of `/lol-end-of-game/v1/eog-stats-block`.
///
/// Authoritative field facts (live-validated 2026-05-31):
///   - `gameEndedInEarlySurrender` (bool) — true on a remake; if set we CANCEL
///     rather than resolve a win/lose.
///   - `teams[]` — find the team with `isPlayerTeam == true`, read its
///     `isWinningTeam` for the outcome.
///   - `queueId` is empty in the EOG block — use `queueType` for filtering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EogStatsBlock {
    /// Remake flag. True → the game was a remake (early-surrender on a leaver).
    #[serde(default)]
    pub game_ended_in_early_surrender: bool,
    /// Queue type string, e.g. "RANKED_SOLO_5x5", "ARAM", "PRACTICETOOL".
    /// (`queueId` is empty in the EOG block, so this is the queue signal.)
    #[serde(default)]
    pub queue_type: String,
    /// The teams in the game. Resolve reads the one with `is_player_team`.
    #[serde(default)]
    pub teams: Vec<EogTeam>,
    /// The streamer's own line on the scoreboard. Absent in a sparse block.
    #[serde(default)]
    pub local_player: Option<EogPlayer>,
}

/// `localPlayer` in the EOG block. Verified on a ranked game (2026-12-05):
/// `stats.CHAMPIONS_KILLED` and `stats.NUM_DEATHS` matched the in-game
/// scoreboard (Live Client Data `playerscores`) at the end of the game.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EogPlayer {
    #[serde(default)]
    pub stats: EogPlayerStats,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EogPlayerStats {
    #[serde(rename = "CHAMPIONS_KILLED", default)]
    pub kills: Option<u32>,
    #[serde(rename = "NUM_DEATHS", default)]
    pub deaths: Option<u32>,
}

impl EogStatsBlock {
    /// Whether the block carries real result data. The EOG endpoint can return
    /// a 200 *before* the block is populated; every field is `#[serde(default)]`
    /// so that sparse body deserializes cleanly — but an empty `teams` array can
    /// never resolve a winner. Treat it as NOT READY (the caller retries on the
    /// next ending-phase transition / tick) rather than refunding a real game
    /// off a half-written block.
    pub fn is_populated(&self) -> bool {
        !self.teams.is_empty()
    }

    /// The streamer's (kills, deaths), when the block has them.
    pub fn local_score(&self) -> Option<(u32, u32)> {
        let s = &self.local_player.as_ref()?.stats;
        Some((s.kills?, s.deaths?))
    }
}

/// Win / lose outcome for a resolved prediction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Win,
    Lose,
}

/// Why a prediction was canceled (refund-all). Surfaced to the UI and sent to
/// the backend's cancel endpoint as the `reason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CancelReason {
    /// Remake — EOG `gameEndedInEarlySurrender: true`. Refund.
    Remake,
    /// A custom (non-matchmade) game slipped through to resolution.
    Custom,
    /// ARAM with the ARAM toggle off (we should not have created, but cancel
    /// defensively if we somehow have an open prediction).
    Aram,
    /// We waited past the deadline for a stats block that never came.
    Timeout,
    /// Champ select dissolved before the game started (someone dodged or the
    /// lobby fell apart). Distinct from `Custom` so the UI can explain
    /// the refund correctly.
    Dodge,
    /// League crashed mid-game (`InProgress → None` without `WaitingForStats`),
    /// the open prediction is dead, refund it.
    ClientCrash,
    /// The streamer (or a mod) hit the manual "Cancel current prediction"
    /// button.
    Manual,
    /// On app restart we found a stale open prediction we cannot map to a live
    /// game; cancel it so chat's points are refunded rather than stuck.
    StaleReconcile,
    /// Betting closed with too few predictors, or with everyone on one side,
    /// and the streamer turned on "Refund if chat is quiet".
    Quiet,
}

/// What the machine wants the backend to do. The machine emits intents; it
/// never performs the action itself.
// The shared `Prediction` suffix is intentional: at call sites these read as
// `PredictionIntent::CreatePrediction` / `ResolvePrediction` / `CancelPrediction`,
// which is clearer than bare `Create`/`Resolve`/`Cancel` when matched far from
// the type. Suppress clippy's variant-name lint rather than rename across the
// machine + bot match arms.
#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PredictionIntent {
    /// Open a "Will [streamer] win?" prediction. Fired on entry to ChampSelect.
    CreatePrediction,
    /// Resolve the open prediction to the given outcome.
    ResolvePrediction { outcome: Outcome },
    /// Cancel + refund the open prediction.
    CancelPrediction { reason: CancelReason },
}

/// A prediction we believe is open, persisted to disk so we can reconcile it
/// after an app restart. The machine itself only cares whether one exists
/// (`Some`/`None`) and what phase the client is in; the identifiers travel with
/// it so the caller can resolve/cancel the right Twitch prediction on the
/// backend. `Default` exists for tests and for the "nothing persisted" case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OpenPrediction {
    /// Twitch prediction id returned by the create call.
    pub prediction_id: String,
    /// Our per-game correlation id (one game = one session).
    pub game_session_id: String,
    /// The queue type captured when the game started, if known. Lets reconcile
    /// re-apply the per-queue suppression without a fresh EOG block.
    pub queue_type: String,
}

/// Per-queue creation toggles + ARAM opt-in. Defaults:
/// Solo/Duo on, Flex on, Quickplay on, ARAM off,
/// Customs off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub solo_duo_enabled: bool,
    pub flex_enabled: bool,
    pub quickplay_enabled: bool,
    /// Off by default — ARAM is opt-in (queueId 450 / queueType "ARAM").
    pub aram_enabled: bool,
    /// Customs are never auto-predicted; kept as an explicit flag so the
    /// no-create decision is data-driven, not a buried `false`.
    pub customs_enabled: bool,
    /// How long an open prediction may sit in a `None`-after-`InProgress` hole
    /// (no `WaitingForStats`) before we treat it as a client crash. Plan says
    /// 90s; stored as whole seconds so `Settings` stays trivially `Eq`.
    pub client_crash_timeout_secs: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            solo_duo_enabled: true,
            flex_enabled: true,
            quickplay_enabled: true,
            aram_enabled: false,
            customs_enabled: false,
            client_crash_timeout_secs: 90,
        }
    }
}

impl Settings {
    /// Whether we should create a prediction for the given queue type string.
    ///
    /// We only know the queue with certainty from the EOG block's `queueType`;
    /// at ChampSelect we usually don't have it yet, so [`PredictionMachine`]
    /// creates on ChampSelect and relies on this + the EOG path to suppress /
    /// cancel the queues we don't want. This function is the single source of
    /// truth for the per-queue matrix.
    ///
    /// Unknown / empty queue strings default to *allowed* (we'd rather create a
    /// prediction we can resolve than silently no-op a real ranked game whose
    /// queueType we failed to recognise). Customs and ARAM are the explicit
    /// exceptions.
    pub fn allows_queue_type(&self, queue_type: &str) -> bool {
        match queue_type {
            ARAM_QUEUE_TYPE => self.aram_enabled,
            CUSTOM_QUEUE_TYPE => self.customs_enabled,
            "RANKED_SOLO_5x5" => self.solo_duo_enabled,
            "RANKED_FLEX_SR" => self.flex_enabled,
            // Quickplay / Normal draft / blind all ride the quickplay toggle.
            "QUICKPLAY" | "NORMAL" | "GAME_SELECT_QUICKPLAY" | "NORMAL_DRAFT" | "NORMAL_BLIND" => {
                self.quickplay_enabled
            }
            // Empty or unrecognised → allow (resolve-able real game beats a
            // missed prediction). Customs/ARAM never fall here — they're above.
            _ => true,
        }
    }
}

// --- Champ-select queue gate ------------------------------------------------
//
// At champ select we don't have the EOG `queueType` yet, so the create gate
// reads `/lol-gameflow/v1/session` instead. The shape below is the defensive
// subset: every field is optional because the exact LCU payload is only
// partially verified against in-repo docs (`gameData.queue.id` and
// `gameData.isCustomGame` are documented; the rest is best-effort). Missing
// fields parse as `None` and the gate FAILS OPEN for matchmade-looking games —
// the EOG queue suppression in `resolve_from_eog` is the second line of
// defence.

/// Defensive mirror of the `/lol-gameflow/v1/session` subset the gate reads.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameflowSession {
    pub game_data: GameflowGameData,
}

/// `gameData` slice: the queue descriptor + the custom-game flag.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameflowGameData {
    pub queue: GameflowQueue,
    pub is_custom_game: Option<bool>,
}

/// `gameData.queue` slice. `id` 420/440/400/430 are the matchmade SR queues
/// (ranked solo / ranked flex / normal draft / normal blind); 450 is ARAM;
/// 0 is a custom lobby.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameflowQueue {
    pub id: Option<i64>,
    /// e.g. "RANKED_SOLO_5x5", "PRACTICETOOL".
    #[serde(rename = "type")]
    pub queue_type: Option<String>,
    /// e.g. "CLASSIC", "ARAM", "TFT", "CHERRY" (Arena), "PRACTICETOOL".
    pub game_mode: Option<String>,
    /// e.g. "PvP", "VersusAi".
    pub category: Option<String>,
}

/// The gate's verdict for a champ-select queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueGateDecision {
    /// Real matchmade game (or matchmade-looking with missing fields) — create.
    Allow,
    /// Skip the create; the string is the human-readable reason for the log/UI.
    Skip(String),
}

/// Decide at champ select whether to auto-create a prediction for this queue.
///
/// Order: custom/practice flags first (hard skip unless the customs toggle is
/// on), then bot/PvE category, then the known queue-id matrix (respecting the
/// per-queue settings), then a game-mode fallback for ids we don't recognise.
/// Unknown/missing fields default to ALLOW — we'd rather create a prediction
/// we can resolve than silently no-op a real ranked game — and the EOG-side
/// `allows_queue_type` suppression catches anything that slips through.
pub fn queue_gate(session: &GameflowSession, settings: &Settings) -> QueueGateDecision {
    use QueueGateDecision::{Allow, Skip};
    let data = &session.game_data;
    let queue = &data.queue;

    // Custom lobby (includes Practice Tool) — never auto-predict unless the
    // explicit customs toggle is on.
    if data.is_custom_game == Some(true) && !settings.customs_enabled {
        return Skip("custom game".to_string());
    }
    if queue.queue_type.as_deref() == Some(CUSTOM_QUEUE_TYPE) && !settings.customs_enabled {
        return Skip("practice tool".to_string());
    }
    // Bot / co-op-vs-AI games are not real matchmade results.
    if matches!(queue.category.as_deref(), Some("VersusAi") | Some("PvE")) {
        return Skip("vs-AI / PvE queue".to_string());
    }

    // Known queue ids — the most reliable signal when present.
    match queue.id {
        Some(420) if !settings.solo_duo_enabled => return Skip("solo/duo toggle off".to_string()),
        Some(440) if !settings.flex_enabled => return Skip("flex toggle off".to_string()),
        // 400 = normal draft, 430 = normal blind, 490 = quickplay.
        Some(400) | Some(430) | Some(490) if !settings.quickplay_enabled => {
            return Skip("quickplay/normals toggle off".to_string())
        }
        Some(ARAM_QUEUE_ID) if !settings.aram_enabled => {
            return Skip("ARAM (toggle off)".to_string())
        }
        Some(420) | Some(440) | Some(400) | Some(430) | Some(490) | Some(ARAM_QUEUE_ID) => {
            return Allow
        }
        Some(0) if !settings.customs_enabled => return Skip("custom (queue id 0)".to_string()),
        _ => {}
    }

    // Mode-based fallback for unrecognised or missing queue ids.
    match queue.game_mode.as_deref() {
        Some("ARAM") if !settings.aram_enabled => Skip("ARAM (toggle off)".to_string()),
        Some("TFT") => Skip("TFT".to_string()),
        Some("CHERRY") => Skip("Arena".to_string()),
        Some("PRACTICETOOL") if !settings.customs_enabled => Skip("practice tool".to_string()),
        // CLASSIC, unknown modes, or missing → allow (matchmade-looking).
        _ => Allow,
    }
}
