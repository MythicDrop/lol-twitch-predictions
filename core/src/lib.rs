//! Everything the app does except drawing it: finds the League client, runs
//! the prediction state machine, talks to Twitch, and saves state. The window
//! (native/) only shows what `bot::Bot` reports and forwards the streamer's
//! clicks.

pub mod bot;
pub mod lcu;
pub mod log;
pub mod prediction;
pub mod secret;
pub mod store;
pub mod twitch;
pub mod app;
