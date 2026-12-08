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
    /// The style's own colours. Dial and Bar's own are Neutral's.
    Signature,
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

/// The stream overlay's shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Shape {
    /// The half dial, on a tall card.
    #[default]
    Dial,
    /// One bar across a wide strip, for the top or bottom of the stream.
    Bar,
    /// A rope between the two sides on a cream strip; the knot slides to
    /// the side ahead. Its own colours and font.
    Tug,
    /// Two candy keycaps; the side ahead sits taller. Its own colours and font.
    Keys,
    /// Two speech bubbles that grow with their share. Its own colours and font.
    Chat,
    /// A TV scorebug: two team slabs meeting at a round clock.
    Scorebug,
    /// A fight card's tale of the tape: two corners and their numbers.
    Tape,
    /// A racing timing tower: the sides as P1 and P2, and the gap.
    Tower,
    /// A racetrack tote board in LED dots: what each side pays.
    Tote,
    /// A sportsbook odds board: each side's line and which way it moved.
    Odds,
    /// A win-probability chart of the split over time.
    Momentum,
}

impl Shape {
    pub const ALL: [Shape; 11] = [
        Shape::Dial,
        Shape::Bar,
        Shape::Tug,
        Shape::Keys,
        Shape::Chat,
        Shape::Scorebug,
        Shape::Tape,
        Shape::Tower,
        Shape::Tote,
        Shape::Odds,
        Shape::Momentum,
    ];

    /// Dial and Bar are plain cards in the picked palette, and take a
    /// finish; the others bring their own colours and font.
    pub fn themed(self) -> bool {
        matches!(self, Shape::Dial | Shape::Bar)
    }
}

/// How the stream overlay's card is painted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Finish {
    /// The card's colour, all the way through.
    #[default]
    Solid,
    /// See-through, so the game shows behind it.
    Glass,
    /// A sticker: a thick white edge, stitching and sparkles.
    Cute,
}

/// How one overlay style looks. Each style keeps its own, so trying
/// another style and coming back finds it as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StyleLook {
    /// Signature is the style's own colours.
    pub palette: Palette,
    /// Custom's two side colours, first side first, as RGB.
    pub custom: [[u8; 3]; 2],
    /// Custom's card colour, as RGB.
    pub card: [u8; 3],
    /// None is the style's own font.
    pub font: Option<Font>,
    /// Only Dial and Bar use it.
    pub finish: Finish,
}

impl Default for StyleLook {
    fn default() -> Self {
        Self { palette: Palette::Signature, custom: [[84, 150, 255], [236, 84, 84]], card: [0x25, 0x26, 0x2c], font: None, finish: Finish::Solid }
    }
}

/// Every style's look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Styles {
    pub dial: StyleLook,
    pub bar: StyleLook,
    pub tug: StyleLook,
    pub keys: StyleLook,
    pub chat: StyleLook,
    pub scorebug: StyleLook,
    pub tape: StyleLook,
    pub tower: StyleLook,
    pub tote: StyleLook,
    pub odds: StyleLook,
    pub momentum: StyleLook,
}

impl Styles {
    pub fn get(&self, shape: Shape) -> &StyleLook {
        match shape {
            Shape::Dial => &self.dial,
            Shape::Bar => &self.bar,
            Shape::Tug => &self.tug,
            Shape::Keys => &self.keys,
            Shape::Chat => &self.chat,
            Shape::Scorebug => &self.scorebug,
            Shape::Tape => &self.tape,
            Shape::Tower => &self.tower,
            Shape::Tote => &self.tote,
            Shape::Odds => &self.odds,
            Shape::Momentum => &self.momentum,
        }
    }

    pub fn get_mut(&mut self, shape: Shape) -> &mut StyleLook {
        match shape {
            Shape::Dial => &mut self.dial,
            Shape::Bar => &mut self.bar,
            Shape::Tug => &mut self.tug,
            Shape::Keys => &mut self.keys,
            Shape::Chat => &mut self.chat,
            Shape::Scorebug => &mut self.scorebug,
            Shape::Tape => &mut self.tape,
            Shape::Tower => &mut self.tower,
            Shape::Tote => &mut self.tote,
            Shape::Odds => &mut self.odds,
            Shape::Momentum => &mut self.momentum,
        }
    }
}

/// The stream overlay's style, and how each style looks. The app window
/// follows the picked style's look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", from = "SavedColors")]
pub struct Colors {
    pub shape: Shape,
    pub styles: Styles,
}

impl Colors {
    /// `shape`, picked, in `look`; every other style as it starts.
    pub fn with(shape: Shape, look: StyleLook) -> Self {
        let mut c = Colors { shape, ..Colors::default() };
        *c.look_mut() = look;
        c
    }

    /// The picked style's look.
    pub fn look(&self) -> &StyleLook {
        self.styles.get(self.shape)
    }

    pub fn look_mut(&mut self) -> &mut StyleLook {
        self.styles.get_mut(self.shape)
    }
}

/// `Colors` as any version saved it. Before each style kept its own look
/// there was one palette, font and finish for Dial and Bar, and one palette
/// and font (`stylePalette`, `styleFont`) for every other style.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct SavedColors {
    shape: Shape,
    styles: Option<Styles>,
    palette: Option<Palette>,
    custom: Option<[[u8; 3]; 2]>,
    card: Option<[u8; 3]>,
    font: Option<Font>,
    finish: Option<Finish>,
    style_palette: Option<Palette>,
    style_font: Option<Font>,
}

impl From<SavedColors> for Colors {
    fn from(c: SavedColors) -> Self {
        if let Some(styles) = c.styles {
            return Colors { shape: c.shape, styles };
        }
        let base = StyleLook { custom: c.custom.unwrap_or(StyleLook::default().custom), card: c.card.unwrap_or(StyleLook::default().card), ..StyleLook::default() };
        // Neutral and Classic were Dial and Bar's own look all along.
        let themed = StyleLook {
            palette: match c.palette.unwrap_or(Palette::Neutral) {
                Palette::Neutral => Palette::Signature,
                p => p,
            },
            font: c.font.filter(|f| *f != Font::Classic),
            finish: c.finish.unwrap_or_default(),
            ..base
        };
        let other = StyleLook { palette: c.style_palette.unwrap_or(Palette::Signature), font: c.style_font, ..base };
        let mut styles = Styles::default();
        for shape in Shape::ALL {
            *styles.get_mut(shape) = if shape.themed() { themed } else { other };
        }
        Colors { shape: c.shape, styles }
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
    /// The stream overlay shows only around a prediction: while it's open,
    /// a few seconds after it locks, and `overlay_hold_secs` once the result
    /// is in. Off by default: the overlay always shows.
    pub overlay_hide: bool,
    pub overlay_hold_secs: u32,
    /// Refund a prediction once betting closes if chat was too quiet: fewer
    /// than `quiet_min` people predicted, or nobody picked one of the sides.
    /// Off by default. The overlay shows no result for it, just goes back to
    /// waiting for the next game.
    pub quiet_cancel: bool,
    pub quiet_min: u32,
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
            overlay_hide: false,
            overlay_hold_secs: 30,
            quiet_cancel: false,
            quiet_min: 2,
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
        self.overlay_hold_secs = self.overlay_hold_secs.clamp(5, 300);
        self.quiet_min = self.quiet_min.clamp(1, 50);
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
    fn the_overlay_always_shows_unless_told_to_hide() {
        let s: AppSettings = serde_json::from_str(r#"{"onboarded":true}"#).expect("parses");
        assert_eq!((s.overlay_hide, s.overlay_hold_secs), (false, 30));
        let s: AppSettings = serde_json::from_str(r#"{"overlayHide":true,"overlayHoldSecs":9999}"#).expect("parses");
        assert_eq!((s.overlay_hide, s.sanitized().overlay_hold_secs), (true, 300));
    }

    #[test]
    fn older_settings_carry_over_to_each_style() {
        let parse = |j: &str| serde_json::from_str::<AppSettings>(j).expect("parses").colors;
        let c = parse(r#"{"onboarded":true}"#);
        assert_eq!(c, Colors::default());
        assert_eq!(*c.look(), StyleLook::default());
        // Saved before the card colour existed: it gets the default card.
        let c = parse(r#"{"colors":{"palette":"custom","custom":[[1,2,3],[4,5,6]]}}"#);
        assert_eq!(*c.look(), StyleLook { palette: Palette::Custom, custom: [[1, 2, 3], [4, 5, 6]], ..StyleLook::default() });
        let c = parse(r#"{"colors":{"palette":"monochrome","card":[9,8,7]}}"#);
        assert_eq!((c.look().palette, c.look().card), (Palette::Monochrome, [9, 8, 7]));
        // A palette that was removed opens as Dial's own and keeps the rest.
        let c = parse(r#"{"colors":{"palette":"ember","card":[9,8,7]}}"#);
        assert_eq!((c.look().palette, c.look().card), (Palette::Signature, [9, 8, 7]));
        // Dial and Bar share the old palette, font and finish; the other
        // styles share the old style palette and font, and stay solid.
        let c = parse(r#"{"colors":{"palette":"navy","font":"bubbly","finish":"glass","shape":"bar","stylePalette":"redline","styleFont":"wide"}}"#);
        assert_eq!(c.shape, Shape::Bar);
        for shape in Shape::ALL {
            let l = c.styles.get(shape);
            let want = if shape.themed() { (Palette::Navy, Some(Font::Bubbly), Finish::Glass) } else { (Palette::Redline, Some(Font::Wide), Finish::Solid) };
            assert_eq!((l.palette, l.font, l.finish), want, "{shape:?}");
        }
        // Classic was Dial's own font.
        let c = parse(r#"{"colors":{"palette":"navy","font":"classic"}}"#);
        assert_eq!((c.look().palette, c.look().font), (Palette::Navy, None));
        let c = parse(r#"{"colors":{"shape":"tote"}}"#);
        assert_eq!((c.shape, *c.look()), (Shape::Tote, StyleLook::default()));
    }

    #[test]
    fn each_style_keeps_its_own_look() {
        let mut c = Colors { shape: Shape::Tug, ..Colors::default() };
        c.look_mut().palette = Palette::Pastel;
        c.look_mut().font = Some(Font::Arcade);
        c.shape = Shape::Odds;
        assert_eq!(*c.look(), StyleLook::default());
        let back: Colors = serde_json::from_str(&serde_json::to_string(&c).expect("saves")).expect("parses");
        assert_eq!(back, c);
        assert_eq!((back.styles.tug.palette, back.styles.tug.font), (Palette::Pastel, Some(Font::Arcade)));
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
