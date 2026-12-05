//! Prediction state machine: the decision core.
//!
//! Pure local logic. It decides *what* should happen to a Twitch Prediction
//! (create / resolve / cancel) from League client gameflow signals. It never
//! talks to Twitch, opens sockets or owns timers; `bot.rs` feeds it and carries
//! out the intents it returns. That keeps the whole lifecycle unit-testable.
//!
//! ```text
//! Idle ──ChampSelect──▶ ChampSelect(create) ──GameStart/InProgress──▶ InGame
//!                                                                        │
//!  Idle ◀──Resolved|Canceled──◀ AwaitingResult ◀──WaitingForStats/EndOfGame
//! ```

mod machine;
mod types;

#[allow(unused_imports)]
pub use machine::{reconcile, CreateResult, PredictionMachine, PredictionState, ReconcileDecision};
#[allow(unused_imports)]
pub use types::{
    queue_gate, CancelReason, EogPlayer, EogPlayerStats, EogStatsBlock, EogTeam, GameflowPhase, GameflowSession,
    OpenPrediction, Outcome, PredictionIntent, QueueGateDecision, Settings,
};
