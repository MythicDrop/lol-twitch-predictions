//! The prediction state machine.
//!
//! [`PredictionMachine`] is a small struct wrapping a [`PredictionState`] and a
//! copy of the [`Settings`]. Drive it with three inputs:
//!   - [`PredictionMachine::on_phase`] — a gameflow phase transition.
//!   - [`PredictionMachine::on_create_result`] — the backend's answer to a
//!     `CreatePrediction` intent (so a streamer's manual prediction → 4xx →
//!     [`CreateResult::Conflict`] surfaces without retry-looping).
//!   - [`PredictionMachine::on_eog`] — the end-of-game stats block, the only
//!     thing that can tell a remake from a real win/lose.
//!
//! Plus two off-phase decisions modelled as data, not live timers:
//!   - [`PredictionMachine::on_crash_check`] — given the elapsed time since we
//!     fell into a `None` hole mid-game, decide whether to cancel as a crash.
//!   - [`reconcile`] — given a persisted open prediction and the current phase
//!     on app restart, decide adopt / resolve-via-eog / cancel.
//!
//! Every public decision returns `Option<PredictionIntent>` (or for reconcile,
//! a small result type). `None` means "no action" and is the common case.

use super::types::{
    CancelReason, EogStatsBlock, GameflowPhase, OpenPrediction, Outcome, PredictionIntent, Settings,
};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The backend's response to a `CreatePrediction` intent. The machine needs to
/// know this so it can land in [`PredictionState::ManualActive`] on conflict
/// instead of spinning on retries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CreateResult {
    /// Twitch accepted the create; a prediction is now open.
    Created,
    /// Twitch returned a 4xx "only one active prediction at a time" — the
    /// streamer made one by hand. Do not retry.
    Conflict,
    /// Any other failure (network, 5xx). The caller may retry create on the
    /// next phase tick; the machine stays in `ChampSelect` awaiting a verdict.
    Failed,
}

/// The lifecycle state. `ChampSelect`/`InGame`/`AwaitingResult` all imply there
/// is (or should be) an open prediction; `Idle`, `Resolved`, `Canceled`, and
/// `ManualActive` do not own one of ours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PredictionState {
    /// Nothing in flight. Resting state between games.
    Idle,
    /// In champ select; we have emitted (or are about to emit) a create.
    ChampSelect,
    /// Game is live. The betting window locks itself at 180s on Twitch's side;
    /// we just track that a prediction is open and awaiting a result.
    InGame,
    /// Game is winding down (WaitingForStats / PreEndOfGame / EndOfGame); we are
    /// waiting for the EOG stats block to decide resolve-vs-cancel.
    AwaitingResult,
    /// The streamer has a manual Twitch prediction up, so ours can't fire.
    /// We sit here (no retry loop) until we return to a clean `Idle`.
    ManualActive,
    /// Terminal-for-this-game: resolved to an outcome. Collapses to `Idle` on
    /// the next `None`.
    Resolved,
    /// Terminal-for-this-game: canceled/refunded. Collapses to `Idle` on `None`.
    Canceled,
}

/// The decision [`reconcile`] reaches on app restart with a persisted open
/// prediction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReconcileDecision {
    /// No open prediction was persisted (or current phase says nothing to do).
    /// Start fresh in `Idle`.
    StartIdle,
    /// A game is still live for this prediction — adopt it and keep tracking.
    Adopt { state: PredictionState },
    /// The game already ended; emit this intent (resolve via EOG or cancel).
    Emit {
        intent: PredictionIntent,
        next: PredictionState,
    },
}

/// The prediction state machine. Cheap to clone; holds no I/O handles.
#[derive(Debug, Clone)]
pub struct PredictionMachine {
    state: PredictionState,
    settings: Settings,
}

impl PredictionMachine {
    /// Start idle with the given settings.
    pub fn new(settings: Settings) -> Self {
        Self {
            state: PredictionState::Idle,
            settings,
        }
    }

    /// Construct already in a known state (used by [`reconcile`] and tests).
    pub fn with_state(settings: Settings, state: PredictionState) -> Self {
        Self { settings, state }
    }

    /// The current state.
    pub fn state(&self) -> PredictionState {
        self.state
    }

    /// Whether we believe a prediction of ours is open and unresolved.
    pub fn has_open_prediction(&self) -> bool {
        matches!(
            self.state,
            PredictionState::ChampSelect
                | PredictionState::InGame
                | PredictionState::AwaitingResult
        )
    }

    /// Drive the machine with a gameflow phase transition. Returns the intent to
    /// emit, if any.
    ///
    /// Note: ChampSelect is the ONLY create trigger. We never pre-arm on
    /// ReadyCheck — `ReadyCheck → Matchmaking` is a real decline bounce.
    pub fn on_phase(&mut self, phase: GameflowPhase, ctx: &Settings) -> Option<PredictionIntent> {
        // Keep the working settings in sync with whatever the caller passes in;
        // settings can change between games via the UI.
        self.settings = ctx.clone();

        match (self.state, phase) {
            // --- Create path ------------------------------------------------
            // Entry to ChampSelect from a non-open state → create. Customs are
            // surfaced to the machine as GameflowPhase::Custom and never create.
            (PredictionState::Idle, GameflowPhase::ChampSelect)
            | (PredictionState::Resolved, GameflowPhase::ChampSelect)
            | (PredictionState::Canceled, GameflowPhase::ChampSelect) => {
                self.state = PredictionState::ChampSelect;
                Some(PredictionIntent::CreatePrediction)
            }
            // A NEW champ select while still awaiting the previous game's
            // result: the EOG block never arrived and the streamer is already
            // queuing again. Proceed with the new game's create — the
            // bot sees the stale open session and dispatches a cancel
            // for it before the new create (chat's points get refunded instead
            // of staying locked forever, and the new game isn't suppressed).
            (PredictionState::AwaitingResult, GameflowPhase::ChampSelect) => {
                self.state = PredictionState::ChampSelect;
                Some(PredictionIntent::CreatePrediction)
            }
            // A custom-game lobby/flow at any point: never create. If we somehow
            // hold an open prediction, that's handled on the EOG/None path.
            (_, GameflowPhase::Custom) => {
                if !self.has_open_prediction() {
                    self.state = PredictionState::Idle;
                }
                None
            }

            // --- Champ select aborted (dodge) -------------------------------
            // ChampSelect → None/Lobby/Matchmaking means the lobby dissolved
            // (someone dodged) before the game started. Twitch auto-cancels a
            // prediction that never locked, but we emit an explicit cancel so
            // the backend + UI agree, then return to Idle.
            (
                PredictionState::ChampSelect,
                GameflowPhase::None | GameflowPhase::Lobby | GameflowPhase::Matchmaking,
            ) => {
                self.state = PredictionState::Idle;
                Some(PredictionIntent::CancelPrediction {
                    reason: CancelReason::Dodge,
                })
            }

            // --- Into the game ---------------------------------------------
            (PredictionState::ChampSelect, GameflowPhase::GameStart)
            | (PredictionState::ChampSelect, GameflowPhase::InProgress) => {
                self.state = PredictionState::InGame;
                None
            }
            // Reconnect mid-game is a no-op; the prediction stays open.
            (PredictionState::InGame, GameflowPhase::Reconnect) => None,

            // --- Game ending → await the stats block ------------------------
            (
                PredictionState::InGame,
                GameflowPhase::WaitingForStats
                | GameflowPhase::PreEndOfGame
                | GameflowPhase::EndOfGame,
            )
            | (
                PredictionState::AwaitingResult,
                GameflowPhase::WaitingForStats
                | GameflowPhase::PreEndOfGame
                | GameflowPhase::EndOfGame,
            ) => {
                // Phase alone can't distinguish a remake — wait for on_eog().
                self.state = PredictionState::AwaitingResult;
                None
            }

            // --- Terminal collapse ------------------------------------------
            // Any resolved/canceled/manual state returns to Idle on None.
            (
                PredictionState::Resolved
                | PredictionState::Canceled
                | PredictionState::ManualActive,
                GameflowPhase::None,
            ) => {
                self.state = PredictionState::Idle;
                None
            }

            // --- Client crash mid-game (InProgress → None, no WaitingForStats)
            // We do NOT cancel immediately: a brief client blip can produce a
            // transient None. We move to AwaitingResult and let on_crash_check()
            // decide once a timeout elapses (so it's unit-testable as data).
            (PredictionState::InGame, GameflowPhase::None) => {
                self.state = PredictionState::AwaitingResult;
                None
            }

            // --- The hole was a blip: the game is live again ------------------
            // AwaitingResult normally ends via on_eog/on_crash_check, but if the
            // gameflow reports the game live again (the client recovered from a
            // transient None, or relaunched into Reconnect after a crash) the
            // game never actually ended. Return to InGame so the crash timeout
            // doesn't refund a prediction on a game that's still being played.
            // A NEW game can't reach these phases without passing ChampSelect
            // (handled above), so this can only be the same game.
            (
                PredictionState::AwaitingResult,
                GameflowPhase::GameStart | GameflowPhase::InProgress | GameflowPhase::Reconnect,
            ) => {
                self.state = PredictionState::InGame;
                None
            }

            // Everything else is a no-op transition (e.g. Lobby→Matchmaking,
            // ReadyCheck bounce, Unknown phases, AwaitingResult→None which is
            // handled by on_eog/on_crash_check, etc.).
            _ => None,
        }
    }

    /// Inform the machine of the backend's response to a create attempt.
    ///
    /// - [`CreateResult::Created`] → confirmed open (stay in ChampSelect/InGame).
    /// - [`CreateResult::Conflict`] → a manual Twitch prediction is active;
    ///   move to `ManualActive` and stop. Returns `None` (no retry intent).
    /// - [`CreateResult::Failed`] → stay put; caller may retry next tick.
    pub fn on_create_result(&mut self, result: CreateResult) -> Option<PredictionIntent> {
        match result {
            CreateResult::Created => None,
            CreateResult::Conflict => {
                self.state = PredictionState::ManualActive;
                None
            }
            CreateResult::Failed => None,
        }
    }

    /// Feed the end-of-game stats block. This is the authoritative resolve
    /// point: remake-first, then ARAM/customs suppression, then
    /// isPlayerTeam→isWinningTeam. Only acts if we hold an open prediction.
    pub fn on_eog(&mut self, eog: &EogStatsBlock) -> Option<PredictionIntent> {
        if !self.has_open_prediction() {
            return None;
        }
        // A sparse 200 (empty `teams[]` — the endpoint answered before the
        // block was populated) is NOT a result. Stay in AwaitingResult; the
        // caller retries on the next ending-phase transition / tick, and the
        // crash-timeout path caps the wait.
        if !eog.is_populated() {
            return None;
        }
        let intent = resolve_from_eog(eog, &self.settings);
        self.state = match intent {
            PredictionIntent::ResolvePrediction { .. } => PredictionState::Resolved,
            PredictionIntent::CancelPrediction { .. } => PredictionState::Canceled,
            // resolve_from_eog never returns CreatePrediction; guard anyway.
            PredictionIntent::CreatePrediction => self.state,
        };
        Some(intent)
    }

    /// Decide whether an open prediction stuck in the `None`-after-`InProgress`
    /// hole has been there long enough to call it a client crash.
    ///
    /// Modelled as pure data: the caller measures elapsed wall-clock since the
    /// hole opened and passes it in. Returns `Some(Cancel{ClientCrash})` once
    /// `elapsed >= client_crash_timeout_secs` *and* we still hold an open
    /// prediction in `AwaitingResult`; otherwise `None` (keep waiting — the EOG
    /// block may still arrive for a slow-stats game).
    pub fn on_crash_check(&mut self, elapsed: Duration) -> Option<PredictionIntent> {
        if self.state != PredictionState::AwaitingResult {
            return None;
        }
        let deadline = Duration::from_secs(self.settings.client_crash_timeout_secs);
        if elapsed >= deadline {
            self.state = PredictionState::Canceled;
            Some(PredictionIntent::CancelPrediction {
                reason: CancelReason::ClientCrash,
            })
        } else {
            None
        }
    }

    /// Betting closed and chat was too quiet to make it a real prediction.
    /// Cancels iff one is open.
    pub fn on_quiet_cancel(&mut self) -> Option<PredictionIntent> {
        if self.has_open_prediction() {
            self.state = PredictionState::Canceled;
            Some(PredictionIntent::CancelPrediction {
                reason: CancelReason::Quiet,
            })
        } else {
            None
        }
    }

    /// The streamer/mod hit "Cancel current prediction". Cancels iff one is open.
    pub fn on_manual_cancel(&mut self) -> Option<PredictionIntent> {
        if self.has_open_prediction() {
            self.state = PredictionState::Canceled;
            Some(PredictionIntent::CancelPrediction {
                reason: CancelReason::Manual,
            })
        } else {
            None
        }
    }
}

/// The EOG resolve decision — the most safety-critical function here.
///
/// Order matters:
///   1. **Remake first.** `game_ended_in_early_surrender == true` → CANCEL
///      (refund). A remake fires EndOfGame identically to a real game, so this
///      check must precede any win/lose read.
///   2. **Suppress queues we shouldn't have predicted.** If the queue type is
///      a custom or an ARAM-with-ARAM-off, cancel/refund rather than resolve —
///      defends against a prediction that slipped through the create gate.
///   3. **Win/lose.** Find the team with `is_player_team == true`, read its
///      `is_winning_team`. No player team found (malformed block) → CANCEL
///      with `Timeout` rather than guess an outcome.
///
/// Pure function: takes the block + settings, returns the intent. No state.
pub fn resolve_from_eog(eog: &EogStatsBlock, settings: &Settings) -> PredictionIntent {
    // 1. Remake — refund, never resolve.
    if eog.game_ended_in_early_surrender {
        return PredictionIntent::CancelPrediction {
            reason: CancelReason::Remake,
        };
    }

    // 2. Queue-type suppression. allows_queue_type() encodes the per-queue
    //    matrix; map a disallowed queue to the most specific cancel reason.
    if !settings.allows_queue_type(&eog.queue_type) {
        let reason = match eog.queue_type.as_str() {
            super::types::ARAM_QUEUE_TYPE => CancelReason::Aram,
            super::types::CUSTOM_QUEUE_TYPE => CancelReason::Custom,
            _ => CancelReason::Custom,
        };
        return PredictionIntent::CancelPrediction { reason };
    }

    // 3. Win/lose from the player's team.
    match eog.teams.iter().find(|t| t.is_player_team) {
        Some(team) => PredictionIntent::ResolvePrediction {
            outcome: if team.is_winning_team {
                Outcome::Win
            } else {
                Outcome::Lose
            },
        },
        // Malformed block with no player team — don't guess; refund.
        None => PredictionIntent::CancelPrediction {
            reason: CancelReason::Timeout,
        },
    }
}

/// Reconcile a persisted open prediction against the live phase on app restart.
///
/// - No persisted prediction → [`ReconcileDecision::StartIdle`].
/// - Game still live (`ChampSelect`/`GameStart`/`InProgress`/`Reconnect`) →
///   [`ReconcileDecision::Adopt`] into the matching state and keep tracking.
/// - Game ended (`WaitingForStats`/`PreEndOfGame`/`EndOfGame`) → the caller
///   should fetch the EOG block; we signal that by returning an `Adopt` into
///   `AwaitingResult` so the next `on_eog` resolves it.
/// - Anything else with an open prediction (notably `None` — the game is gone
///   and we can no longer get an EOG block) → [`ReconcileDecision::Emit`] a
///   `Cancel(StaleReconcile)` so chat's points are refunded, not stuck.
pub fn reconcile(open: Option<OpenPrediction>, current_phase: GameflowPhase) -> ReconcileDecision {
    let Some(_open) = open else {
        return ReconcileDecision::StartIdle;
    };

    match current_phase {
        GameflowPhase::ChampSelect => ReconcileDecision::Adopt {
            state: PredictionState::ChampSelect,
        },
        GameflowPhase::GameStart | GameflowPhase::InProgress | GameflowPhase::Reconnect => {
            ReconcileDecision::Adopt {
                state: PredictionState::InGame,
            }
        }
        GameflowPhase::WaitingForStats | GameflowPhase::PreEndOfGame | GameflowPhase::EndOfGame => {
            // Game is ending and a stats block is still reachable — adopt into
            // AwaitingResult; the caller's next on_eog() does the resolve.
            ReconcileDecision::Adopt {
                state: PredictionState::AwaitingResult,
            }
        }
        // None / Lobby / Matchmaking / etc.: the game we had a prediction on is
        // gone and unrecoverable. Refund rather than leave points locked.
        _ => ReconcileDecision::Emit {
            intent: PredictionIntent::CancelPrediction {
                reason: CancelReason::StaleReconcile,
            },
            next: PredictionState::Canceled,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prediction::types::{
        queue_gate, EogTeam, GameflowGameData, GameflowQueue, GameflowSession, QueueGateDecision,
        Settings,
    };

    // --- helpers ---------------------------------------------------------

    fn settings() -> Settings {
        Settings::default()
    }

    /// Build a normal (non-remake) EOG block where the player won/lost on a
    /// given queue type.
    fn eog(queue_type: &str, player_won: bool, remake: bool) -> EogStatsBlock {
        EogStatsBlock {
            local_player: None,
            game_ended_in_early_surrender: remake,
            queue_type: queue_type.to_string(),
            teams: vec![
                EogTeam {
                    is_player_team: false,
                    is_winning_team: !player_won,
                },
                EogTeam {
                    is_player_team: true,
                    is_winning_team: player_won,
                },
            ],
        }
    }

    fn create() -> PredictionIntent {
        PredictionIntent::CreatePrediction
    }
    fn win() -> PredictionIntent {
        PredictionIntent::ResolvePrediction {
            outcome: Outcome::Win,
        }
    }
    fn lose() -> PredictionIntent {
        PredictionIntent::ResolvePrediction {
            outcome: Outcome::Lose,
        }
    }
    fn cancel(reason: CancelReason) -> PredictionIntent {
        PredictionIntent::CancelPrediction { reason }
    }

    // --- GameflowPhase parsing ------------------------------------------

    #[test]
    fn parses_all_known_phases() {
        use GameflowPhase::*;
        let cases = [
            ("None", None),
            ("Lobby", Lobby),
            ("Matchmaking", Matchmaking),
            ("ReadyCheck", ReadyCheck),
            ("ChampSelect", ChampSelect),
            ("GameStart", GameStart),
            ("InProgress", InProgress),
            ("Reconnect", Reconnect),
            ("WaitingForStats", WaitingForStats),
            ("PreEndOfGame", PreEndOfGame),
            ("EndOfGame", EndOfGame),
            ("Custom", Custom),
            ("TerminatedInError", TerminatedInError),
        ];
        for (s, want) in cases {
            assert_eq!(GameflowPhase::from_lcu_str(s), want, "phase {s}");
            assert_eq!(s.parse::<GameflowPhase>().unwrap(), want, "FromStr {s}");
        }
    }

    #[test]
    fn unknown_phase_is_unknown_not_panic() {
        assert_eq!(GameflowPhase::from_lcu_str("Wat"), GameflowPhase::Unknown);
        assert_eq!("".parse::<GameflowPhase>().unwrap(), GameflowPhase::Unknown);
    }

    // --- Happy path full sequence ---------------------------------------

    #[test]
    fn happy_path_create_to_resolve_win() {
        let s = settings();
        let mut m = PredictionMachine::new(s.clone());
        assert_eq!(m.state(), PredictionState::Idle);

        // None → Lobby → Matchmaking → ReadyCheck: no-ops, no create.
        for p in [
            GameflowPhase::None,
            GameflowPhase::Lobby,
            GameflowPhase::Matchmaking,
            GameflowPhase::ReadyCheck,
        ] {
            assert_eq!(m.on_phase(p, &s), None, "{p:?} should be a no-op");
        }
        assert_eq!(m.state(), PredictionState::Idle);

        // ChampSelect → create.
        assert_eq!(m.on_phase(GameflowPhase::ChampSelect, &s), Some(create()));
        assert_eq!(m.state(), PredictionState::ChampSelect);
        // Backend confirms.
        assert_eq!(m.on_create_result(CreateResult::Created), None);

        // GameStart → InProgress → InGame.
        assert_eq!(m.on_phase(GameflowPhase::GameStart, &s), None);
        assert_eq!(m.state(), PredictionState::InGame);
        assert_eq!(m.on_phase(GameflowPhase::InProgress, &s), None);
        assert_eq!(m.state(), PredictionState::InGame);

        // WaitingForStats / PreEndOfGame / EndOfGame → AwaitingResult, no intent.
        assert_eq!(m.on_phase(GameflowPhase::WaitingForStats, &s), None);
        assert_eq!(m.state(), PredictionState::AwaitingResult);
        assert_eq!(m.on_phase(GameflowPhase::PreEndOfGame, &s), None);
        assert_eq!(m.on_phase(GameflowPhase::EndOfGame, &s), None);
        assert_eq!(m.state(), PredictionState::AwaitingResult);

        // EOG block (ranked win) → resolve win.
        let intent = m.on_eog(&eog("RANKED_SOLO_5x5", true, false));
        assert_eq!(intent, Some(win()));
        assert_eq!(m.state(), PredictionState::Resolved);

        // None → back to Idle.
        assert_eq!(m.on_phase(GameflowPhase::None, &s), None);
        assert_eq!(m.state(), PredictionState::Idle);
    }

    #[test]
    fn happy_path_resolve_lose() {
        let s = settings();
        let mut m = PredictionMachine::new(s.clone());
        m.on_phase(GameflowPhase::ChampSelect, &s);
        m.on_phase(GameflowPhase::InProgress, &s);
        m.on_phase(GameflowPhase::EndOfGame, &s);
        assert_eq!(m.on_eog(&eog("RANKED_FLEX_SR", false, false)), Some(lose()));
        assert_eq!(m.state(), PredictionState::Resolved);
    }

    // --- ReadyCheck must NOT pre-arm ------------------------------------

    #[test]
    fn ready_check_does_not_create() {
        let s = settings();
        let mut m = PredictionMachine::new(s.clone());
        assert_eq!(m.on_phase(GameflowPhase::ReadyCheck, &s), None);
        assert_eq!(m.state(), PredictionState::Idle);
        // ReadyCheck → Matchmaking bounce (declined queue): still idle, no create.
        assert_eq!(m.on_phase(GameflowPhase::Matchmaking, &s), None);
        assert_eq!(m.state(), PredictionState::Idle);
    }

    #[test]
    fn create_again_after_a_finished_game() {
        let s = settings();
        let mut m = PredictionMachine::new(s.clone());
        m.on_phase(GameflowPhase::ChampSelect, &s);
        m.on_phase(GameflowPhase::InProgress, &s);
        m.on_phase(GameflowPhase::EndOfGame, &s);
        m.on_eog(&eog("RANKED_SOLO_5x5", true, false));
        assert_eq!(m.state(), PredictionState::Resolved);
        // Next champ select creates again straight from Resolved.
        assert_eq!(m.on_phase(GameflowPhase::ChampSelect, &s), Some(create()));
        assert_eq!(m.state(), PredictionState::ChampSelect);
    }

    // --- Remake ----------------------------------------------------------

    #[test]
    fn remake_cancels_not_resolves() {
        let s = settings();
        let mut m = PredictionMachine::new(s.clone());
        m.on_phase(GameflowPhase::ChampSelect, &s);
        m.on_phase(GameflowPhase::InProgress, &s);
        m.on_phase(GameflowPhase::EndOfGame, &s);
        // Remake fires EndOfGame just like a real game; the player's team even
        // shows isWinningTeam, but early-surrender wins.
        let intent = m.on_eog(&eog("RANKED_SOLO_5x5", true, true));
        assert_eq!(intent, Some(cancel(CancelReason::Remake)));
        assert_eq!(m.state(), PredictionState::Canceled);
    }

    #[test]
    fn resolve_from_eog_remake_beats_win() {
        // Pure-function: remake check precedes the win read.
        let block = eog("RANKED_SOLO_5x5", true, true);
        assert_eq!(
            resolve_from_eog(&block, &settings()),
            cancel(CancelReason::Remake)
        );
    }

    // --- resolve_from_eog unit matrix -----------------------------------

    #[test]
    fn resolve_from_eog_player_win_and_lose() {
        let s = settings();
        assert_eq!(
            resolve_from_eog(&eog("RANKED_SOLO_5x5", true, false), &s),
            win()
        );
        assert_eq!(
            resolve_from_eog(&eog("RANKED_SOLO_5x5", false, false), &s),
            lose()
        );
    }

    #[test]
    fn resolve_from_eog_no_player_team_refunds() {
        let s = settings();
        let block = EogStatsBlock {
            local_player: None,
            game_ended_in_early_surrender: false,
            queue_type: "RANKED_SOLO_5x5".into(),
            teams: vec![EogTeam {
                is_player_team: false,
                is_winning_team: true,
            }],
        };
        assert_eq!(resolve_from_eog(&block, &s), cancel(CancelReason::Timeout));
    }

    // --- Per-queue matrix ------------------------------------------------

    #[test]
    fn queue_matrix_defaults() {
        let s = Settings::default();
        assert!(s.allows_queue_type("RANKED_SOLO_5x5"));
        assert!(s.allows_queue_type("RANKED_FLEX_SR"));
        assert!(s.allows_queue_type("QUICKPLAY"));
        assert!(s.allows_queue_type("NORMAL_DRAFT"));
        assert!(!s.allows_queue_type("ARAM"));
        assert!(!s.allows_queue_type("PRACTICETOOL"));
        // Unknown / empty default to allowed.
        assert!(s.allows_queue_type(""));
        assert!(s.allows_queue_type("CHERRY"));
    }

    // --- Champ-select queue gate ------------------------------------------

    fn gameflow(
        id: Option<i64>,
        game_mode: Option<&str>,
        is_custom: Option<bool>,
        queue_type: Option<&str>,
        category: Option<&str>,
    ) -> GameflowSession {
        GameflowSession {
            game_data: GameflowGameData {
                queue: GameflowQueue {
                    id,
                    queue_type: queue_type.map(str::to_string),
                    game_mode: game_mode.map(str::to_string),
                    category: category.map(str::to_string),
                },
                is_custom_game: is_custom,
            },
        }
    }

    #[test]
    fn queue_gate_allows_matchmade_sr_queues() {
        let s = settings();
        for id in [420, 440, 400, 430, 490] {
            assert_eq!(
                queue_gate(
                    &gameflow(Some(id), Some("CLASSIC"), Some(false), None, Some("PvP")),
                    &s
                ),
                QueueGateDecision::Allow,
                "queue id {id}"
            );
        }
    }

    #[test]
    fn queue_gate_skips_aram_custom_practice_tft_bots() {
        let s = settings(); // aram off, customs off
        let cases = [
            gameflow(Some(450), Some("ARAM"), Some(false), None, None),
            gameflow(Some(0), Some("CLASSIC"), Some(true), None, None),
            gameflow(
                Some(0),
                Some("PRACTICETOOL"),
                Some(true),
                Some("PRACTICETOOL"),
                None,
            ),
            gameflow(None, Some("TFT"), Some(false), None, None),
            gameflow(None, Some("CHERRY"), Some(false), None, None),
            gameflow(
                Some(870),
                Some("CLASSIC"),
                Some(false),
                None,
                Some("VersusAi"),
            ),
        ];
        for (i, session) in cases.iter().enumerate() {
            assert!(
                matches!(queue_gate(session, &s), QueueGateDecision::Skip(_)),
                "case {i} should skip"
            );
        }
    }

    #[test]
    fn queue_gate_respects_per_queue_toggles() {
        let aram_on = Settings {
            aram_enabled: true,
            ..Default::default()
        };
        assert_eq!(
            queue_gate(
                &gameflow(Some(450), Some("ARAM"), Some(false), None, None),
                &aram_on
            ),
            QueueGateDecision::Allow
        );
        let solo_off = Settings {
            solo_duo_enabled: false,
            ..Default::default()
        };
        assert!(matches!(
            queue_gate(
                &gameflow(Some(420), Some("CLASSIC"), Some(false), None, None),
                &solo_off
            ),
            QueueGateDecision::Skip(_)
        ));
    }

    #[test]
    fn queue_gate_missing_fields_fail_open() {
        // The LCU shape is only partially verified — missing/unknown fields
        // must default to ALLOW so a real ranked game is never silently
        // skipped. The EOG-side suppression is the second line of defence.
        let s = settings();
        assert_eq!(
            queue_gate(&gameflow(None, None, None, None, None), &s),
            QueueGateDecision::Allow
        );
        assert_eq!(
            queue_gate(&GameflowSession::default(), &s),
            QueueGateDecision::Allow
        );
        // Unknown id + CLASSIC matchmade-looking → allow.
        assert_eq!(
            queue_gate(
                &gameflow(Some(9999), Some("CLASSIC"), Some(false), None, Some("PvP")),
                &s
            ),
            QueueGateDecision::Allow
        );
    }

    #[test]
    fn queue_gate_parses_lcu_session_shape() {
        // Defensive serde: extra fields ignored, documented fields land.
        let json = r#"{
            "phase": "ChampSelect",
            "gameData": {
                "queue": { "id": 420, "type": "RANKED_SOLO_5x5", "gameMode": "CLASSIC", "category": "PvP", "mapId": 11 },
                "isCustomGame": false,
                "extra": true
            }
        }"#;
        let session: GameflowSession = serde_json::from_str(json).unwrap();
        assert_eq!(session.game_data.queue.id, Some(420));
        assert_eq!(session.game_data.is_custom_game, Some(false));
        assert_eq!(queue_gate(&session, &settings()), QueueGateDecision::Allow);
    }

    #[test]
    fn aram_off_eog_cancels_with_aram_reason() {
        let s = settings(); // aram_enabled = false
        let mut m = PredictionMachine::new(s.clone());
        m.on_phase(GameflowPhase::ChampSelect, &s);
        m.on_phase(GameflowPhase::InProgress, &s);
        m.on_phase(GameflowPhase::EndOfGame, &s);
        let intent = m.on_eog(&eog("ARAM", true, false));
        assert_eq!(intent, Some(cancel(CancelReason::Aram)));
        assert_eq!(m.state(), PredictionState::Canceled);
    }

    #[test]
    fn aram_on_resolves_normally() {
        let s = Settings {
            aram_enabled: true,
            ..Default::default()
        };
        let mut m = PredictionMachine::new(s.clone());
        m.on_phase(GameflowPhase::ChampSelect, &s);
        m.on_phase(GameflowPhase::InProgress, &s);
        m.on_phase(GameflowPhase::EndOfGame, &s);
        assert_eq!(m.on_eog(&eog("ARAM", true, false)), Some(win()));
    }

    #[test]
    fn flex_off_cancels() {
        let s = Settings {
            flex_enabled: false,
            ..Default::default()
        };
        assert_eq!(
            resolve_from_eog(&eog("RANKED_FLEX_SR", true, false), &s),
            cancel(CancelReason::Custom)
        );
    }

    #[test]
    fn customs_eog_cancels() {
        let s = settings();
        assert_eq!(
            resolve_from_eog(&eog("PRACTICETOOL", true, false), &s),
            cancel(CancelReason::Custom)
        );
    }

    // --- Custom-game phase never creates --------------------------------

    #[test]
    fn custom_phase_never_creates() {
        let s = settings();
        let mut m = PredictionMachine::new(s.clone());
        assert_eq!(m.on_phase(GameflowPhase::Custom, &s), None);
        assert_eq!(m.state(), PredictionState::Idle);
        // Even a ChampSelect immediately after a Custom flow still creates only
        // on ChampSelect (customs use a different lobby; if the LCU reported
        // ChampSelect we treat it as matchmade — that's the create trigger).
        assert_eq!(m.on_phase(GameflowPhase::Custom, &s), None);
        assert_eq!(m.state(), PredictionState::Idle);
    }

    // --- Dodge in champ select ------------------------------------------

    #[test]
    fn dodge_in_champ_select_cancels() {
        let s = settings();
        let mut m = PredictionMachine::new(s.clone());
        m.on_phase(GameflowPhase::ChampSelect, &s);
        assert_eq!(m.state(), PredictionState::ChampSelect);
        // Someone dodged → lobby dissolves back to None. The reason is the
        // distinct Dodge (not Custom) so receipts carry the right provenance.
        let intent = m.on_phase(GameflowPhase::None, &s);
        assert_eq!(intent, Some(cancel(CancelReason::Dodge)));
        assert_eq!(m.state(), PredictionState::Idle);
    }

    // --- New champ select while awaiting the previous result -------------

    #[test]
    fn champ_select_while_awaiting_result_creates_again() {
        let s = settings();
        let mut m = PredictionMachine::new(s.clone());
        m.on_phase(GameflowPhase::ChampSelect, &s);
        m.on_phase(GameflowPhase::InProgress, &s);
        m.on_phase(GameflowPhase::EndOfGame, &s);
        assert_eq!(m.state(), PredictionState::AwaitingResult);
        // The EOG block never arrived; the streamer is already in the next
        // champ select. The machine re-arms (the bot cancels the
        // stale session before dispatching the new create).
        assert_eq!(m.on_phase(GameflowPhase::ChampSelect, &s), Some(create()));
        assert_eq!(m.state(), PredictionState::ChampSelect);
    }

    // --- Sparse EOG block is not-ready, not a refund ----------------------

    #[test]
    fn sparse_eog_block_is_not_ready_then_real_block_resolves() {
        let s = settings();
        let mut m = PredictionMachine::new(s.clone());
        m.on_phase(GameflowPhase::ChampSelect, &s);
        m.on_phase(GameflowPhase::InProgress, &s);
        m.on_phase(GameflowPhase::WaitingForStats, &s);
        // 200 with an all-defaults body (teams=[], queueType="") — the block
        // isn't populated yet. Must NOT resolve or refund; keep waiting.
        let sparse = EogStatsBlock {
            local_player: None,
            game_ended_in_early_surrender: false,
            queue_type: String::new(),
            teams: vec![],
        };
        assert!(!sparse.is_populated());
        assert_eq!(m.on_eog(&sparse), None);
        assert_eq!(m.state(), PredictionState::AwaitingResult);
        // The retried fetch returns the real block → normal resolve.
        assert_eq!(m.on_eog(&eog("RANKED_SOLO_5x5", true, false)), Some(win()));
        assert_eq!(m.state(), PredictionState::Resolved);
    }

    #[test]
    fn populated_block_with_no_player_team_still_refunds() {
        // Distinct from sparse: teams are present but none is the player's —
        // a malformed block, not a not-ready one. Refund (existing behavior).
        let s = settings();
        let block = EogStatsBlock {
            local_player: None,
            game_ended_in_early_surrender: false,
            queue_type: "RANKED_SOLO_5x5".into(),
            teams: vec![EogTeam {
                is_player_team: false,
                is_winning_team: true,
            }],
        };
        assert!(block.is_populated());
        assert_eq!(resolve_from_eog(&block, &s), cancel(CancelReason::Timeout));
    }

    // --- Manual prediction conflict (4xx) -------------------------------

    #[test]
    fn manual_conflict_lands_in_manual_active_no_retry() {
        let s = settings();
        let mut m = PredictionMachine::new(s.clone());
        assert_eq!(m.on_phase(GameflowPhase::ChampSelect, &s), Some(create()));
        // Backend says 4xx — streamer already has a prediction up.
        assert_eq!(m.on_create_result(CreateResult::Conflict), None);
        assert_eq!(m.state(), PredictionState::ManualActive);
        // Subsequent phase ticks do NOT re-emit create (no retry loop).
        assert_eq!(m.on_phase(GameflowPhase::InProgress, &s), None);
        assert_eq!(m.on_phase(GameflowPhase::EndOfGame, &s), None);
        assert_eq!(m.state(), PredictionState::ManualActive);
        // Game ends → None clears us back to Idle.
        assert_eq!(m.on_phase(GameflowPhase::None, &s), None);
        assert_eq!(m.state(), PredictionState::Idle);
    }

    #[test]
    fn create_failed_does_not_change_state() {
        let s = settings();
        let mut m = PredictionMachine::new(s.clone());
        m.on_phase(GameflowPhase::ChampSelect, &s);
        assert_eq!(m.on_create_result(CreateResult::Failed), None);
        assert_eq!(m.state(), PredictionState::ChampSelect);
    }

    // --- Client crash ----------------------------------------------------

    #[test]
    fn client_crash_inprogress_to_none_then_timeout_cancels() {
        let s = settings(); // 90s
        let mut m = PredictionMachine::new(s.clone());
        m.on_phase(GameflowPhase::ChampSelect, &s);
        m.on_phase(GameflowPhase::InProgress, &s);
        // Crash: InProgress → None without WaitingForStats.
        assert_eq!(m.on_phase(GameflowPhase::None, &s), None);
        assert_eq!(m.state(), PredictionState::AwaitingResult);
        // Before the deadline: keep waiting.
        assert_eq!(m.on_crash_check(Duration::from_secs(89)), None);
        assert_eq!(m.state(), PredictionState::AwaitingResult);
        // At/after the deadline: cancel as crash.
        let intent = m.on_crash_check(Duration::from_secs(90));
        assert_eq!(intent, Some(cancel(CancelReason::ClientCrash)));
        assert_eq!(m.state(), PredictionState::Canceled);
    }

    #[test]
    fn crash_check_is_noop_when_not_awaiting() {
        let s = settings();
        let mut m = PredictionMachine::new(s.clone());
        // In ChampSelect, a crash-check should do nothing.
        m.on_phase(GameflowPhase::ChampSelect, &s);
        assert_eq!(m.on_crash_check(Duration::from_secs(999)), None);
        assert_eq!(m.state(), PredictionState::ChampSelect);
    }

    #[test]
    fn transient_none_blip_returns_to_ingame_no_false_crash() {
        // InProgress -> None (blip) -> InProgress: the game never ended. The
        // machine must return to InGame so a later crash check can't refund
        // a live game's prediction.
        let s = settings();
        let mut m = PredictionMachine::new(s.clone());
        m.on_phase(GameflowPhase::ChampSelect, &s);
        m.on_phase(GameflowPhase::InProgress, &s);
        assert_eq!(m.on_phase(GameflowPhase::None, &s), None);
        assert_eq!(m.state(), PredictionState::AwaitingResult);
        // Blip resolves - the LCU reports the game live again.
        assert_eq!(m.on_phase(GameflowPhase::InProgress, &s), None);
        assert_eq!(m.state(), PredictionState::InGame);
        // A crash check way past the deadline is now a no-op (not awaiting).
        assert_eq!(m.on_crash_check(Duration::from_secs(999)), None);
        assert_eq!(m.state(), PredictionState::InGame);
        // And the game still ends normally.
        m.on_phase(GameflowPhase::WaitingForStats, &s);
        assert_eq!(m.on_eog(&eog("RANKED_SOLO_5x5", true, false)), Some(win()));
    }

    #[test]
    fn reconnect_after_crash_hole_returns_to_ingame() {
        // Client crashed mid-game (InProgress -> None), then the streamer
        // relaunched and the client rejoined the running game (Reconnect /
        // GameStart). Same game, still live -> back to InGame.
        let s = settings();
        for live_phase in [GameflowPhase::Reconnect, GameflowPhase::GameStart] {
            let mut m = PredictionMachine::new(s.clone());
            m.on_phase(GameflowPhase::ChampSelect, &s);
            m.on_phase(GameflowPhase::InProgress, &s);
            m.on_phase(GameflowPhase::None, &s); // crash hole
            assert_eq!(m.state(), PredictionState::AwaitingResult);
            assert_eq!(m.on_phase(live_phase, &s), None, "{live_phase:?}");
            assert_eq!(m.state(), PredictionState::InGame, "{live_phase:?}");
        }
    }

    #[test]
    fn slow_stats_eog_arrives_before_crash_deadline() {
        // The InProgress→None hole can also precede a slow legitimate stats
        // block. If EOG arrives before on_crash_check fires, we resolve.
        let s = settings();
        let mut m = PredictionMachine::new(s.clone());
        m.on_phase(GameflowPhase::ChampSelect, &s);
        m.on_phase(GameflowPhase::InProgress, &s);
        m.on_phase(GameflowPhase::None, &s); // AwaitingResult
                                             // Stats block shows up after 30s.
        assert_eq!(m.on_crash_check(Duration::from_secs(30)), None);
        assert_eq!(
            m.on_eog(&eog("RANKED_SOLO_5x5", false, false)),
            Some(lose())
        );
        assert_eq!(m.state(), PredictionState::Resolved);
    }

    // --- Reconnect mid-game ---------------------------------------------

    #[test]
    fn reconnect_keeps_prediction_open() {
        let s = settings();
        let mut m = PredictionMachine::new(s.clone());
        m.on_phase(GameflowPhase::ChampSelect, &s);
        m.on_phase(GameflowPhase::InProgress, &s);
        assert_eq!(m.on_phase(GameflowPhase::Reconnect, &s), None);
        assert_eq!(m.state(), PredictionState::InGame);
        // Then a normal end.
        m.on_phase(GameflowPhase::WaitingForStats, &s);
        assert_eq!(m.on_eog(&eog("RANKED_SOLO_5x5", true, false)), Some(win()));
    }

    // --- Manual cancel button -------------------------------------------

    #[test]
    fn manual_cancel_button_cancels_open_prediction() {
        let s = settings();
        let mut m = PredictionMachine::new(s.clone());
        m.on_phase(GameflowPhase::ChampSelect, &s);
        m.on_phase(GameflowPhase::InProgress, &s);
        assert_eq!(m.on_manual_cancel(), Some(cancel(CancelReason::Manual)));
        assert_eq!(m.state(), PredictionState::Canceled);
    }

    #[test]
    fn manual_cancel_noop_when_idle() {
        let mut m = PredictionMachine::new(settings());
        assert_eq!(m.on_manual_cancel(), None);
        assert_eq!(m.state(), PredictionState::Idle);
    }

    // --- on_eog guards when nothing open --------------------------------

    #[test]
    fn on_eog_noop_when_no_open_prediction() {
        let mut m = PredictionMachine::new(settings());
        // Idle: an EOG block with no open prediction is ignored.
        assert_eq!(m.on_eog(&eog("RANKED_SOLO_5x5", true, false)), None);
        assert_eq!(m.state(), PredictionState::Idle);
    }

    // --- Reconcile across restart ---------------------------------------

    #[test]
    fn reconcile_no_open_starts_idle() {
        assert_eq!(
            reconcile(None, GameflowPhase::None),
            ReconcileDecision::StartIdle
        );
        assert_eq!(
            reconcile(None, GameflowPhase::InProgress),
            ReconcileDecision::StartIdle
        );
    }

    #[test]
    fn reconcile_live_game_adopts_ingame() {
        let open = Some(OpenPrediction::default());
        for p in [
            GameflowPhase::GameStart,
            GameflowPhase::InProgress,
            GameflowPhase::Reconnect,
        ] {
            assert_eq!(
                reconcile(open.clone(), p),
                ReconcileDecision::Adopt {
                    state: PredictionState::InGame
                },
                "{p:?}"
            );
        }
    }

    #[test]
    fn reconcile_champ_select_adopts_champ_select() {
        assert_eq!(
            reconcile(Some(OpenPrediction::default()), GameflowPhase::ChampSelect),
            ReconcileDecision::Adopt {
                state: PredictionState::ChampSelect
            }
        );
    }

    #[test]
    fn reconcile_game_ending_adopts_awaiting_result() {
        for p in [
            GameflowPhase::WaitingForStats,
            GameflowPhase::PreEndOfGame,
            GameflowPhase::EndOfGame,
        ] {
            assert_eq!(
                reconcile(Some(OpenPrediction::default()), p),
                ReconcileDecision::Adopt {
                    state: PredictionState::AwaitingResult
                },
                "{p:?}"
            );
        }
    }

    #[test]
    fn reconcile_stale_when_game_gone_cancels() {
        // Open prediction but the client is back at None/Lobby — game is gone,
        // EOG unreachable → refund.
        let decision = reconcile(Some(OpenPrediction::default()), GameflowPhase::None);
        assert_eq!(
            decision,
            ReconcileDecision::Emit {
                intent: cancel(CancelReason::StaleReconcile),
                next: PredictionState::Canceled,
            }
        );
        // Same for Lobby.
        assert_eq!(
            reconcile(Some(OpenPrediction::default()), GameflowPhase::Lobby),
            ReconcileDecision::Emit {
                intent: cancel(CancelReason::StaleReconcile),
                next: PredictionState::Canceled,
            }
        );
    }
}
