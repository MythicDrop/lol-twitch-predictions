//! Files in the app's data folder (%APPDATA%\<identifier> on Windows):
//!   settings.json      — what the streamer picked in Settings
//!   state.json         — the open prediction, queued Twitch calls, recent games
//!   twitch-token.dat   — the Twitch sign-in, encrypted with DPAPI (never leaves this computer)

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::Path;

use crate::prediction::Settings as MachineSettings;

/// Write via a temp file + rename so a crash mid-write can't corrupt the file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

pub fn load_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

pub fn save_json<T: Serialize>(path: &Path, value: &T) {
    match serde_json::to_vec_pretty(value) {
        Ok(bytes) => {
            if let Err(e) = write_atomic(path, &bytes) {
                crate::log!("[store] could not save {}: {e}", path.display());
            }
        }
        Err(e) => crate::log!("[store] could not encode {}: {e}", path.display()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Queues {
    pub solo_duo: bool,
    pub flex: bool,
    pub normals: bool,
    pub aram: bool,
    pub customs: bool,
}

impl Default for Queues {
    fn default() -> Self {
        Self { solo_duo: true, flex: true, normals: true, aram: false, customs: false }
    }
}

pub const TITLE_MAX: usize = 45; // Twitch limit for a prediction title
/// Twitch limit for one answer's title ("limited to a maximum of 25 characters",
/// https://dev.twitch.tv/docs/api/reference/predictions, Create Prediction).
pub const LABEL_MAX: usize = 25;
pub const WINDOW_MIN: u32 = 30;
pub const WINDOW_MAX: u32 = 1800; // Twitch allows 1–1800 seconds

pub const BET_N_MIN: u8 = 1;
pub const BET_N_MAX: u8 = 30;

/// What chat bets on. Win is the classic question; the two stat bets are
/// paid from your own kills or deaths when the game ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Bet {
    #[default]
    Win,
    Kills { n: u8 },
    Deaths { n: u8 },
}

impl Bet {
    /// Surprise me: one of the three questions, from `roll`. Kills and deaths
    /// keep this bet's number when it's one of them (10 kills, 5 deaths otherwise).
    pub fn surprise(self, roll: u64) -> Bet {
        let kills = if let Bet::Kills { n } = self { n } else { 10 };
        let deaths = if let Bet::Deaths { n } = self { n } else { 5 };
        [Bet::Win, Bet::Kills { n: kills }, Bet::Deaths { n: deaths }][(roll % 3) as usize]
    }

    /// The question viewers see. Win uses the title from Settings.
    pub fn title(&self, win_title: &str) -> String {
        match self {
            Bet::Win => win_title.to_string(),
            Bet::Kills { n } => format!("Will I get {n}+ kills?"),
            Bet::Deaths { n } => format!("Will I die {n}+ times?"),
        }
    }

    /// The two choices, first one is the "yes" side the chart follows.
    pub fn outcomes(&self) -> [&'static str; 2] {
        match self {
            Bet::Win => ["Win", "Lose"],
            _ => ["Yes", "No"],
        }
    }

    pub fn is_stat(&self) -> bool {
        !matches!(self, Bet::Win)
    }

    /// For a stat bet: does this score pay the first choice (Yes)?
    pub fn yes(&self, kills: u32, deaths: u32) -> Option<bool> {
        match *self {
            Bet::Win => None,
            Bet::Kills { n } => Some(kills >= u32::from(n)),
            Bet::Deaths { n } => Some(deaths >= u32::from(n)),
        }
    }

    fn sanitized(self) -> Self {
        let c = |n: u8| n.clamp(BET_N_MIN, BET_N_MAX);
        match self {
            Bet::Win => Bet::Win,
            Bet::Kills { n } => Bet::Kills { n: c(n) },
            Bet::Deaths { n } => Bet::Deaths { n: c(n) },
        }
    }
}

/// The window's and the overlay's colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Palette {
    /// Graphite, blue for the first side and red for the second. Settings
    /// saved with a palette since removed (Midnight, Forest, Royal, Ember)
    /// open in Neutral.
    #[default]
    #[serde(alias = "midnight", alias = "forest", alias = "royal", alias = "ember")]
    Neutral,
    /// Periwinkle, mint and pink.
    Pastel,
    /// Berry pink, sky blue and pink.
    Bubblegum,
    /// Charcoal, white and grey.
    Monochrome,
    /// Bright red, white and black.
    Redline,
    /// Deep blue, orange and pink.
    Navy,
    /// The card's colour and each side's colour picked by the streamer.
    Custom,
}

/// The overlay card's font, for its numbers and words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Font {
    /// Condensed Bahnschrift, from Windows.
    #[default]
    Classic,
    /// Fredoka: round and soft.
    Bubbly,
    /// Lilita One: heavy and cartoony.
    Chunky,
    /// Bungee: capitals, like a sign.
    Arcade,
    /// Unbounded: wide.
    Wide,
    /// Chakra Petch: angular.
    Esports,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Colors {
    pub palette: Palette,
    /// Custom's two side colours, first side first, as RGB.
    pub custom: [[u8; 3]; 2],
    /// Custom's card colour, as RGB. The window around it follows.
    pub card: [u8; 3],
    /// The card's font. Settings saved before it existed get Classic.
    pub font: Font,
}

impl Default for Colors {
    fn default() -> Self {
        Self { palette: Palette::Neutral, custom: [[84, 150, 255], [236, 84, 84]], card: [0x25, 0x26, 0x2c], font: Font::Classic }
    }
}

/// The longest icon kept, in chars: enough for a family or flag emoji.
pub const ICON_MAX: usize = 16;

/// Icons the streamer picked in place of the defaults, as emoji text (from
/// the Windows emoji panel, Win + .). Empty keeps the default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Icons {
    pub win: String,
    pub lose: String,
    pub yes: String,
    pub no: String,
    pub kills: String,
    pub deaths: String,
    pub points: String,
    pub viewers: String,
}

impl Icons {
    pub fn all_mut(&mut self) -> [&mut String; 8] {
        [&mut self.win, &mut self.lose, &mut self.yes, &mut self.no, &mut self.kills, &mut self.deaths, &mut self.points, &mut self.viewers]
    }

    fn sanitized(mut self) -> Self {
        for s in self.all_mut() {
            *s = s.trim().chars().take(ICON_MAX).collect();
        }
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub colors: Colors,
    pub icons: Icons,
    pub title: String,
    pub window_secs: u32,
    pub queues: Queues,
    /// What the next prediction asks.
    pub bet: Bet,
    pub onboarded: bool,
    /// No predictions open while this is on.
    pub paused: bool,
    /// Each game asks a random question (win, kills or deaths) instead of `bet`.
    pub surprise: bool,
    /// A Windows notification when a prediction opens and when it ends. Off by
    /// default: a full-desktop capture would show it on stream.
    pub notify: bool,
    /// The version that last ran, so the window can say what's new after an update.
    pub last_version: String,
    /// The two answers of a Win bet, as chat sees them (Win and Lose by default).
    pub labels: [String; 2],
    /// Check GitHub once a day for a new version and get it ready to install.
    pub auto_update: bool,
    /// Advanced: use your own Twitch app instead of the built-in one.
    /// Only settable by editing settings.json.
    pub twitch_client_id: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            colors: Colors::default(),
            icons: Icons::default(),
            title: "Will I win this game?".into(),
            window_secs: 180,
            queues: Queues::default(),
            bet: Bet::Win,
            onboarded: false,
            paused: false,
            surprise: false,
            notify: false,
            last_version: String::new(),
            labels: ["Win".into(), "Lose".into()],
            auto_update: true,
            twitch_client_id: String::new(),
        }
    }
}

impl AppSettings {
    /// Clamp anything a hand-edited file or the UI could get wrong.
    pub fn sanitized(mut self) -> Self {
        let t: String = self.title.trim().chars().take(TITLE_MAX).collect();
        self.title = if t.is_empty() { Self::default().title } else { t };
        self.window_secs = self.window_secs.clamp(WINDOW_MIN, WINDOW_MAX);
        self.twitch_client_id = self.twitch_client_id.trim().to_string();
        self.bet = self.bet.sanitized();
        self.icons = self.icons.sanitized();
        let fix = |s: &str| s.trim().chars().take(LABEL_MAX).collect::<String>();
        let labels = [fix(&self.labels[0]), fix(&self.labels[1])];
        // Two answers, both named, and not the same: Twitch matches the
        // winner by title, so a tie could pay the wrong side.
        self.labels = if labels.iter().any(String::is_empty) || labels[0].eq_ignore_ascii_case(&labels[1]) {
            Self::default().labels
        } else {
            labels
        };
        self
    }

    /// The answers the next prediction offers: the labels for a Win bet,
    /// Yes and No for kills or deaths.
    pub fn choices(&self) -> [String; 2] {
        self.choices_for(self.bet)
    }

    /// The answers `bet` offers.
    pub fn choices_for(&self, bet: Bet) -> [String; 2] {
        if bet.is_stat() { bet.outcomes().map(String::from) } else { self.labels.clone() }
    }

    pub fn machine(&self) -> MachineSettings {
        MachineSettings {
            solo_duo_enabled: self.queues.solo_duo,
            flex_enabled: self.queues.flex,
            quickplay_enabled: self.queues.normals,
            aram_enabled: self.queues.aram,
            customs_enabled: self.queues.customs,
            client_crash_timeout_secs: 90,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_settings_get_the_neutral_palette() {
        let s: AppSettings = serde_json::from_str(r#"{"onboarded":true}"#).expect("parses");
        assert_eq!(s.colors, Colors::default());
        assert_eq!(s.colors.palette, Palette::Neutral);
        let s: AppSettings = serde_json::from_str(r#"{"colors":{"palette":"custom","custom":[[1,2,3],[4,5,6]]}}"#).expect("parses");
        // Saved before the card colour existed: it gets the default card.
        assert_eq!(s.colors, Colors { palette: Palette::Custom, custom: [[1, 2, 3], [4, 5, 6]], card: Colors::default().card, font: Font::Classic });
        let s: AppSettings = serde_json::from_str(r#"{"colors":{"palette":"monochrome","card":[9,8,7]}}"#).expect("parses");
        assert_eq!((s.colors.palette, s.colors.card), (Palette::Monochrome, [9, 8, 7]));
        // A palette that was removed opens in Neutral and keeps the rest.
        let s: AppSettings = serde_json::from_str(r#"{"colors":{"palette":"ember","card":[9,8,7]}}"#).expect("parses");
        assert_eq!((s.colors.palette, s.colors.card), (Palette::Neutral, [9, 8, 7]));
        let s: AppSettings = serde_json::from_str(r#"{"colors":{"palette":"navy"}}"#).expect("parses");
        assert_eq!(s.colors.palette, Palette::Navy);
        let s: AppSettings = serde_json::from_str(r#"{"colors":{"palette":"navy","font":"bubbly"}}"#).expect("parses");
        assert_eq!((s.colors.palette, s.colors.font), (Palette::Navy, Font::Bubbly));
    }

    #[test]
    fn icons_are_trimmed_and_short() {
        let icons = Icons { win: "  🦀 ".into(), lose: "x".repeat(40), ..Default::default() };
        let s = AppSettings { icons, ..Default::default() }.sanitized();
        assert_eq!(s.icons.win, "🦀");
        assert_eq!(s.icons.lose.chars().count(), ICON_MAX);
        assert_eq!(s.icons.yes, "");
    }

    #[test]
    fn sanitize_clamps_title_and_window() {
        let s = AppSettings { title: "x".repeat(60), window_secs: 5, ..Default::default() }.sanitized();
        assert_eq!(s.title.chars().count(), TITLE_MAX);
        assert_eq!(s.window_secs, WINDOW_MIN);
        let s = AppSettings { title: "   ".into(), window_secs: 99_999, ..Default::default() }.sanitized();
        assert_eq!(s.title, AppSettings::default().title);
        assert_eq!(s.window_secs, WINDOW_MAX);
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let s: AppSettings = serde_json::from_str(r#"{"title":"Do I win?"}"#).unwrap();
        assert_eq!(s.title, "Do I win?");
        assert_eq!(s.window_secs, 180);
        assert!(s.queues.solo_duo && !s.queues.aram);
        assert_eq!(s.bet, Bet::Win);
    }

    #[test]
    fn bet_round_trips_and_clamps() {
        let s: AppSettings = serde_json::from_str(r#"{"bet":{"kind":"kills","n":99}}"#).unwrap();
        assert_eq!(s.sanitized().bet, Bet::Kills { n: BET_N_MAX });
        let b = Bet::Deaths { n: 5 };
        assert_eq!(serde_json::to_string(&b).unwrap(), r#"{"kind":"deaths","n":5}"#);
        assert_eq!(b.title("x"), "Will I die 5+ times?");
        assert_eq!(b.yes(0, 5), Some(true));
        assert_eq!(b.yes(9, 4), Some(false));
        assert_eq!(Bet::Kills { n: 10 }.yes(10, 0), Some(true));
    }
}
