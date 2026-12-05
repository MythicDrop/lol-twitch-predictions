//! The window: a drawn title bar, three screens (setup, the Twitch code, the
//! main screen), the Settings and Next game pages, a toast, and the stream
//! overlay window. Words and flow carried over from the Tauri app's web UI.

use crate::theme::{self, body, bold, wash, BG, DIM, FAINT, GUTTER, L, M, ON_LIGHT, SPOT, TEXT, WARN, XL};
use crate::ticker::{self, Model, Side, Ticker};
use crate::update::Shown;
use crate::{Bridge, Icon};
use core_bot::app::{now, Action, LoginView, Snapshot};
use core_bot::bot::HistoryEntry;
use core_bot::store::{AppSettings, Bet, BET_N_MAX, BET_N_MIN};
use core_bot::twitch::OutcomeTotal;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Id, Key, Rect, Response, RichText, Sense, Shape, StrokeKind, Ui, UiBuilder, Vec2};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const HEADER: f32 = 48.0;
const BTN_H: f32 = 48.0;
const HOLD_SECS: f64 = 1.2;
const TOAST_SECS: f64 = 1.8;
const BET_DEFAULT_N: (u8, u8) = (10, 5);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Settings,
    Bet,
}

pub struct App {
    bridge: Bridge,
    snap: Option<Snapshot>,
    page: Page,
    /// What the open page edits; sent whole on every change.
    draft: AppSettings,
    title_edit: String,
    disconnect_armed: bool,
    remove_armed: bool,
    /// The last kills and deaths counts picked, so switching back keeps them.
    last_n: (u8, u8),
    ticker: Ticker,
    sample: Ticker,
    demo: Demo,
    hold_from: Option<f64>,
    hold_fired: bool,
    toast: Option<(String, f64)>,
    notice_id: u64,
    overlay: bool,
    overlay_ticker: Ticker,
    chroma: bool,
    /// Answer labels being typed in Settings.
    label_edit: [String; 2],
    /// Start with Windows, as Windows has it registered: None until read
    /// (the registry is read on a worker, never on the window's thread).
    autostart: Arc<Mutex<Option<fastframe_autostart::State>>>,
    /// Started at login (`--start-hidden`): open minimized to the taskbar.
    /// There's no tray, so hidden means minimized, never invisible.
    start_minimized: bool,
    /// The helper relaunched this copy after an update and waits to hear
    /// it started; told after the first frame.
    receipt: Option<fastframe_update::Receipt>,
    /// The helper rolled an update back: said once, as a toast.
    launch_error: Option<String>,
}

/// What the command line asked of this launch.
pub struct Start {
    start_hidden: bool,
    receipt: Option<fastframe_update::Receipt>,
    error: Option<String>,
}

impl Start {
    pub fn take(slot: &Mutex<Option<fastframe_update::Launch>>) -> Self {
        let launch = slot.lock().ok().and_then(|mut l| l.take());
        let start_hidden = launch.as_ref().is_some_and(|l| l.arguments.iter().any(|a| a == fastframe_autostart::START_HIDDEN));
        let (receipt, error) = launch.map_or((None, None), |l| (l.receipt, l.error));
        Self { start_hidden, receipt, error }
    }
}

/// After Remove all my data: undo what lives outside the data folder too
/// (the login start, a downloaded update), then close.
fn exit_removed(updates: &crate::update::Updates) -> ! {
    if let Err(e) = autostart().set(None) {
        core_bot::log!("[app] could not turn off Start with Windows: {e}");
    }
    updates.discard();
    std::process::exit(0);
}

fn autostart() -> fastframe_autostart::Autostart {
    fastframe_autostart::Autostart::new(core_bot::app::APP_ID, "Auto Predictions for League")
}

impl App {
    pub fn new(bridge: Bridge, start: Start) -> Self {
        Self {
            bridge,
            snap: None,
            page: Page::Home,
            draft: AppSettings::default(),
            title_edit: String::new(),
            disconnect_armed: false,
            remove_armed: false,
            last_n: BET_DEFAULT_N,
            ticker: Ticker::default(),
            sample: Ticker::default(),
            demo: Demo::new(),
            hold_from: None,
            hold_fired: false,
            toast: None,
            notice_id: 0,
            overlay: false,
            overlay_ticker: Ticker::default(),
            chroma: false,
            label_edit: [String::new(), String::new()],
            autostart: Arc::new(Mutex::new(None)),
            // Just updated: show the window, so the streamer sees it worked.
            start_minimized: start.start_hidden && start.receipt.is_none(),
            receipt: start.receipt,
            launch_error: start.error,
        }
    }

    /// Takes a new snapshot when the bot changed something. If the bot is
    /// mid-tick, tries again shortly instead of waiting on it.
    fn refresh(&mut self, ctx: &egui::Context) {
        if !self.bridge.dirty.swap(false, Ordering::Relaxed) {
            return;
        }
        match self.bridge.snapshot() {
            Some(s) => {
                if s.removed {
                    exit_removed(&self.bridge.updates);
                }
                self.bridge.updates.set_enabled(s.settings.auto_update);
                if let Some(n) = &s.notice
                    && n.id != self.notice_id {
                        self.notice_id = n.id;
                        let t = ctx.input(|i| i.time);
                        self.toast = Some((n.text.clone(), t + TOAST_SECS));
                    }
                self.snap = Some(s);
            }
            None => {
                self.bridge.dirty.store(true, Ordering::Relaxed);
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
    }

    /// A downloaded update, or one this copy can't install itself.
    fn update_row(&mut self, ui: &mut Ui, live_bet: bool) {
        let Some(shown) = self.bridge.updates.shown() else { return };
        ui.add_space(24.0);
        match shown {
            Shown::Ready(v) if live_bet => para(ui, &format!("Version {v} is ready. Restart after this prediction to update."), DIM),
            Shown::Ready(v) => {
                para(ui, &format!("Version {v} is ready."), DIM);
                ui.add_space(8.0);
                if pill(ui, "Restart to update", None, Kind::Primary, true, false).clicked() {
                    match self.bridge.updates.restart() {
                        // The helper waits for this process to exit.
                        Ok(()) => std::process::exit(0),
                        Err(e) => self.say(ui, &e),
                    }
                }
            }
            Shown::Elsewhere { version, url } => {
                para(ui, &format!("Version {version} is out. This copy can't update itself."), DIM);
                ui.add_space(8.0);
                if pill(ui, "Download", Some((Icon::ExternalLink, true)), Kind::Quiet, true, false).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            }
        }
    }

    fn say(&mut self, ui: &Ui, text: &str) {
        let t = ui.input(|i| i.time);
        self.toast = Some((text.to_owned(), t + TOAST_SECS));
    }

    fn open_page(&mut self, page: Page, snap: &Snapshot) {
        self.draft = snap.settings.clone();
        self.title_edit = self.draft.title.clone();
        self.label_edit = self.draft.labels.clone();
        if page == Page::Settings {
            self.read_autostart();
        }
        match self.draft.bet {
            Bet::Kills { n } => self.last_n.0 = n,
            Bet::Deaths { n } => self.last_n.1 = n,
            Bet::Win => {}
        }
        self.disconnect_armed = false;
        self.remove_armed = false;
        self.page = page;
    }

    fn read_autostart(&self) {
        let (slot, ctx) = (self.autostart.clone(), self.bridge.ctx.clone());
        std::thread::spawn(move || {
            let state = autostart().state();
            *slot.lock().expect("autostart slot") = Some(state);
            if let Some(ctx) = ctx.lock().ok().and_then(|c| c.clone()) {
                ctx.request_repaint();
            }
        });
    }

    /// Registers or removes the login start, then reads back what Windows has.
    fn set_autostart(&self, on: bool) {
        let (slot, ctx) = (self.autostart.clone(), self.bridge.ctx.clone());
        std::thread::spawn(move || {
            let a = autostart();
            // Hidden: at login it opens minimized, out of the way of the stream setup.
            if let Err(e) = a.set(on.then_some(fastframe_autostart::Start::Hidden)) {
                core_bot::log!("[app] could not change Start with Windows: {e}");
            }
            *slot.lock().expect("autostart slot") = Some(a.state());
            if let Some(ctx) = ctx.lock().ok().and_then(|c| c.clone()) {
                ctx.request_repaint();
            }
        });
    }

    fn set_paused(&self, snap: &Snapshot, paused: bool) {
        self.bridge.send(Action::SaveSettings(AppSettings { paused, ..snap.settings.clone() }));
    }

    fn commit_labels(&mut self) {
        let next = AppSettings { labels: self.label_edit.clone(), ..self.draft.clone() }.sanitized();
        self.label_edit = next.labels.clone();
        if next.labels != self.draft.labels {
            self.draft.labels = next.labels;
            self.save();
        }
    }

    fn close_page(&mut self) {
        if self.page == Page::Settings {
            self.commit_title();
            self.commit_labels();
        }
        self.page = Page::Home;
    }

    fn save(&self) {
        self.bridge.send(Action::SaveSettings(self.draft.clone()));
    }

    fn commit_title(&mut self) {
        let t = self.title_edit.trim();
        let next = if t.is_empty() { AppSettings::default().title } else { t.to_owned() };
        if next != self.draft.title {
            self.draft.title = next;
            self.save();
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        BG.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.refresh(&ctx);
        if std::mem::take(&mut self.start_minimized) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        if self.bridge.show.swap(false, Ordering::Relaxed) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        let Some(snap) = self.snap.clone() else {
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        };
        if let Some(receipt) = self.receipt.take() {
            // Off the window's thread; until this lands the helper stands
            // ready to roll back.
            std::thread::spawn(move || receipt.acknowledge());
        }
        if let Some(e) = self.launch_error.take() {
            self.say(ui, &e);
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(BG)).show(ui, |ui| self.window(ui, &snap));
        self.paint_toast(&ctx);
        self.overlay_window(&ctx, &snap);
    }
}

// --------------------------------------------------------------- window ---

impl App {
    fn window(&mut self, ui: &mut Ui, snap: &Snapshot) {
        let full = ui.max_rect();
        let header = Rect::from_min_size(full.min, vec2(full.width(), HEADER));
        // Before the header's buttons, so they keep their clicks.
        fastframe_titlebar::drag(ui, header);

        // Pages only make sense once set up and signed in.
        let signing_in = snap.login.is_some();
        if signing_in || !snap.onboarded {
            self.page = Page::Home;
        }
        if self.page != Page::Home && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.close_page();
        }

        let crumb = match (self.page, &snap.login, snap.onboarded) {
            (Page::Settings, ..) => "Settings".to_owned(),
            (Page::Bet, ..) => "Next game".to_owned(),
            (_, Some(_), _) => "Approve on Twitch".to_owned(),
            (_, None, false) => "Setup".to_owned(),
            _ => status(snap).title,
        };
        self.header(ui, header, snap, &crumb);
        theme::rule(ui.painter(), header.bottom(), full.left(), full.right());

        let body_rect = Rect::from_min_max(pos2(full.left(), header.bottom() + 1.0), full.max);
        ui.scope_builder(UiBuilder::new().max_rect(body_rect), |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin { left: GUTTER as i8, right: GUTTER as i8, top: 24, bottom: 32 })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        match (self.page, &snap.login) {
                            (Page::Settings, _) => self.settings_page(ui, snap),
                            (Page::Bet, _) => self.bet_page(ui),
                            (_, Some(login)) => self.code_screen(ui, login),
                            _ if !snap.onboarded => self.setup_screen(ui, snap),
                            _ => self.main_screen(ui, snap),
                        }
                    });
            });
        });

        fastframe_titlebar::controls(
            ui,
            &fastframe_titlebar::Style { icon: DIM, button: BG, header_height: HEADER },
            &fastframe_titlebar::Labels::default(),
        );
        fastframe_titlebar::resize(ui);
    }

    fn header(&mut self, ui: &mut Ui, r: Rect, snap: &Snapshot, crumb: &str) {
        let fp = fastframe_titlebar::footprint(ui.ctx(), HEADER);
        let y = r.center().y;
        let mut x = r.left() + 12.0 + fp.left;

        if self.page != Page::Home {
            let b = Rect::from_min_size(pos2(x, y - 16.0), Vec2::splat(32.0));
            if icon_button(ui, b, "back", Icon::ArrowLeft, "Back").clicked() {
                self.close_page();
            }
        } else {
            paint_icon(ui, Icon::Dices, pos2(x + 16.0, y), 20.0, TEXT);
        }
        x += 40.0;

        // Right end: Settings and the overlay, beside the caption buttons.
        let mut rx = r.right() - fp.right - 8.0;
        let home = self.page == Page::Home && snap.onboarded && snap.login.is_none();
        if home {
            rx -= 32.0;
            let b = Rect::from_min_size(pos2(rx, y - 16.0), Vec2::splat(32.0));
            if icon_button(ui, b, "settings", Icon::Settings, "Settings").clicked() {
                self.open_page(Page::Settings, snap);
            }
            rx -= 36.0;
            let b = Rect::from_min_size(pos2(rx, y - 16.0), Vec2::splat(32.0));
            let tip = if self.overlay { "Close the stream overlay" } else { "Open the stream overlay" };
            if icon_button(ui, b, "overlay", Icon::Overlay, tip).clicked() {
                self.overlay = !self.overlay;
            }
        }

        // The name, then where you are; the name gives way on narrow windows.
        let p = ui.painter();
        let room = rx - x - 8.0;
        let name_w = p.layout_no_wrap("Auto Predictions".into(), bold(M), TEXT).size().x;
        let crumb_g = p.layout_no_wrap(crumb.to_owned(), body(M), FAINT);
        if self.page == Page::Home && name_w + 12.0 + crumb_g.size().x <= room {
            let t = p.text(pos2(x, y), Align2::LEFT_CENTER, "Auto Predictions", bold(M), TEXT);
            p.galley(pos2(t.right() + 12.0, y - crumb_g.size().y / 2.0), crumb_g, FAINT);
        } else if self.page != Page::Home || name_w <= room {
            let (text, font, color) = if self.page == Page::Home { ("Auto Predictions", bold(M), TEXT) } else { (crumb, bold(M), TEXT) };
            p.text(pos2(x, y), Align2::LEFT_CENTER, text, font, color);
        }
    }
}

// ---------------------------------------------------------------- setup ---

impl App {
    fn setup_screen(&mut self, ui: &mut Ui, snap: &Snapshot) {
        heading(ui, "Let chat bet on every game.");
        ui.add_space(8.0);
        para(ui, "It opens, locks and pays out by itself.", DIM);
        ui.add_space(24.0);

        // A sample bet that moves like a live one, a step every 2 s, only
        // while the window has focus.
        let t = ui.input(|i| i.time);
        if ui.input(|i| i.viewport().focused.unwrap_or(true)) {
            if t - self.demo.last >= 2.0 {
                self.demo.step();
                self.demo.last = t;
            }
            ui.ctx().request_repaint_after(Duration::from_secs_f64((2.0 - (t - self.demo.last)).max(0.05)));
        }
        let spot = ui.painter().add(Shape::Noop);
        let top = ui.cursor().top();
        ui.add_space(20.0);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        let p = ui.painter();
        p.text(row.left_center(), Align2::LEFT_CENTER, "Will I win this game?", bold(M), TEXT);
        let tag = p.layout_no_wrap("Sample".into(), body(M), FAINT);
        let tag_rect = Rect::from_min_size(pos2(row.right() - tag.size().x - 20.0, row.center().y - 14.0), vec2(tag.size().x + 20.0, 28.0));
        p.rect_stroke(tag_rect, CornerRadius::same(14), theme::hairline(), StrokeKind::Inside);
        p.galley(tag_rect.center() - tag.size() / 2.0, tag, FAINT);
        ui.add_space(16.0);
        let m = self.demo.model();
        self.sample.show(ui, &m, 120.0, GUTTER, false);
        ui.add_space(24.0);
        let lit = Rect::from_min_max(pos2(ui.max_rect().left() - GUTTER, top), pos2(ui.max_rect().right() + GUTTER, ui.cursor().top()));
        ui.painter().set(spot, gradient(lit, SPOT, BG));
        ui.add_space(8.0);

        let tw = &snap.twitch;
        let sub = if tw.connected { format!("Signed in as {}", tw.login) } else { "For Affiliates and Partners".into() };
        let row = step_row(ui, Icon::Twitch, "Connect Twitch", &sub);
        if tw.connected {
            done_mark(ui, row, "Connected", true);
        } else if pill_in(ui, row, "connect", "Connect", Kind::Quiet).clicked() {
            self.bridge.send(Action::StartTwitchLogin);
        }
        rule_here(ui);
        let sub = if snap.league_connected { "Client found" } else { "Detected when it opens" };
        let row = step_row(ui, Icon::Gamepad, "Open League", sub);
        done_mark(ui, row, if snap.league_connected { "Found" } else { "Not open" }, snap.league_connected);

        ui.add_space(24.0);
        if pill(ui, "Start", None, Kind::Primary, tw.connected, true).clicked() {
            self.bridge.send(Action::FinishOnboarding);
        }
        if !tw.connected {
            ui.add_space(12.0);
            para(ui, "Connect Twitch to start.", FAINT);
        }
    }

    fn code_screen(&mut self, ui: &mut Ui, login: &LoginView) {
        heading(ui, "Approve on Twitch");
        ui.add_space(8.0);
        para(ui, "Open Twitch, sign in, and enter this code. You only do this once.", DIM);
        ui.add_space(32.0);

        let chars: Vec<char> = login.user_code.chars().collect();
        let shown = if chars.len() == 8 {
            format!("{} {}", chars[..4].iter().collect::<String>(), chars[4..].iter().collect::<String>())
        } else {
            login.user_code.clone()
        };
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        let r = ui.painter().text(row.left_center(), Align2::LEFT_CENTER, shown, bold(XL), TEXT);
        let copy = Rect::from_center_size(pos2(r.right() + 32.0, row.center().y), Vec2::splat(40.0));
        if icon_button(ui, copy, "copy", Icon::Copy, "Copy the code").clicked() {
            ui.ctx().copy_text(login.user_code.clone());
            self.say(ui, "Code copied");
        }
        ui.add_space(16.0);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        paint_icon(ui, Icon::Hourglass, pos2(row.left() + 10.0, row.center().y), 20.0, DIM);
        ui.painter().text(pos2(row.left() + 32.0, row.center().y), Align2::LEFT_CENTER, "Waiting for you to approve on Twitch", body(M), DIM);

        ui.add_space(32.0);
        let url = login.verification_uri.clone();
        let safe = ["https://www.twitch.tv/", "https://twitch.tv/", "https://id.twitch.tv/"].iter().any(|p| url.starts_with(p));
        if pill(ui, "Open Twitch", Some((Icon::ExternalLink, false)), Kind::Primary, safe, true).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
        ui.add_space(8.0);
        if pill(ui, "Back", None, Kind::Quiet, true, true).clicked() {
            self.bridge.send(Action::CancelTwitchLogin);
        }
    }
}

// ----------------------------------------------------------------- main ---

/// One status per state: icon, words, and what else shows (app.js statusModel).
struct Status {
    icon: Icon,
    title: String,
    sub: String,
    warn: bool,
    countdown: bool,
    action: bool,
    resume: bool,
    bet: bool,
    refund: bool,
}

fn status(snap: &Snapshot) -> Status {
    let p = &snap.prediction;
    let s = |icon, title: &str, sub: String| Status { icon, title: title.into(), sub, warn: false, countdown: false, action: false, resume: false, bet: false, refund: false };
    if snap.twitch.expired {
        return Status { warn: true, action: true, ..s(Icon::CircleAlert, "Reconnect Twitch", "Twitch signed you out".into()) };
    }
    if !snap.league_connected {
        return s(Icon::Gamepad, "Open League", "It connects automatically".into());
    }
    if snap.settings.paused && matches!(p.state, "idle" | "skipped") {
        return Status { resume: true, ..s(Icon::Pause, "Paused", "No predictions until you resume".into()) };
    }
    let stat = ticker::is_stat(p.title.as_deref());
    let [first, second] = ticker::labels(p);
    let has = p.outcomes.is_some();
    let reason = |fallback: &str| p.reason.clone().unwrap_or_else(|| fallback.into());
    match p.state {
        "open" => Status {
            countdown: true,
            bet: true,
            refund: true,
            ..s(Icon::Radio, "Betting open", p.queue.clone().unwrap_or_else(|| "Chat is betting now".into()))
        },
        "locked" => Status { bet: true, refund: true, ..s(Icon::Lock, "Bets locked", "Pays out when the game ends".into()) },
        "awaiting" => Status { bet: true, refund: true, ..s(Icon::Hourglass, "Checking result", "Reading the end-of-game screen".into()) },
        "won" if stat => Status { bet: has, ..s(Icon::Check, "It happened", paid_line(p.outcomes.as_deref(), &first)) },
        "won" => Status { bet: has, ..s(Icon::Trophy, "You won", paid_line(p.outcomes.as_deref(), &first)) },
        "lost" if stat => Status { bet: has, ..s(Icon::X, "It didn't happen", paid_line(p.outcomes.as_deref(), &second)) },
        "lost" => Status { bet: has, ..s(Icon::Skull, "You lost", paid_line(p.outcomes.as_deref(), &second)) },
        "refunded" => Status { bet: has, ..s(Icon::Undo, "Refunded", reason("Everyone got their points back")) },
        "skipped" => s(Icon::Ban, "Skipped this game", reason("This mode is off in Settings")),
        "manual" => Status { warn: true, ..s(Icon::CircleAlert, "Your own prediction is up", "End it on Twitch to resume".into()) },
        _ => s(Icon::CircleCheck, "Ready", "Opens a prediction at champ select".into()),
    }
}

/// Where bug reports go.
const BUG_REPORTS: &str = "https://x.com/mythicgodx";

const RIOT_DISCLAIMER: &str = "Auto Predictions for League isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.";

/// What Copy details puts on the clipboard. The log holds no tokens.
fn bug_details() -> String {
    format!("Auto Predictions for League {}\n\nRecent log:\n{}", env!("CARGO_PKG_VERSION"), core_bot::log::tail(40))
}

/// The result's second line. Twitch's totals can be missing (a failed
/// read), which is different from zero people picking the winning side.
fn paid_line(outcomes: Option<&[OutcomeTotal]>, side: &str) -> String {
    let Some(o) = outcomes.and_then(|o| o.iter().find(|o| o.title.eq_ignore_ascii_case(side))) else {
        return format!("Paid everyone who picked {side}");
    };
    match o.users {
        0 => format!("Nobody picked {side}"),
        n => format!("Paid {} who picked {side}", plural(n, "viewer", "viewers")),
    }
}

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn bet_short(b: &Bet) -> String {
    match b {
        Bet::Win => "Win or lose".into(),
        Bet::Kills { n } => format!("{n}+ kills"),
        Bet::Deaths { n } => format!("{n}+ deaths"),
    }
}

impl App {
    fn main_screen(&mut self, ui: &mut Ui, snap: &Snapshot) {
        let st = status(snap);
        let p = &snap.prediction;

        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        paint_icon(ui, st.icon, pos2(row.left() + 10.0, row.top() + 14.0), 20.0, if st.warn { WARN } else { TEXT });
        let painter = ui.painter().clone();
        painter.text(pos2(row.left() + 36.0, row.top() + 14.0), Align2::LEFT_CENTER, &st.title, bold(L), TEXT);
        painter.text(pos2(row.left() + 36.0, row.top() + 42.0), Align2::LEFT_CENTER, &st.sub, body(M), DIM);
        if st.countdown
            && let Some(closes) = p.closes_at {
                let left = ((closes as f64 / 1000.0) - now()).max(0.0).ceil() as u64;
                let txt = format!("{}:{:02}", left / 60, left % 60);
                painter.text(pos2(row.right(), row.top() + 14.0), Align2::RIGHT_CENTER, txt, bold(L), TEXT);
                painter.text(pos2(row.right(), row.top() + 42.0), Align2::RIGHT_CENTER, "left to bet", body(M), FAINT);
                ui.ctx().request_repaint_after(Duration::from_secs(1));
            }
        if st.action && pill_in(ui, row, "reconnect", "Reconnect", Kind::Primary).clicked() {
            self.bridge.send(Action::StartTwitchLogin);
        }
        if st.resume && pill_in(ui, row, "resume", "Resume", Kind::Primary).clicked() {
            self.set_paused(snap, false);
        }

        ui.add_space(16.0);
        let label = format!("Next game · {}", bet_short(&snap.settings.bet));
        let paused = snap.settings.paused;
        ui.horizontal(|ui| {
            if pill(ui, &label, Some((Icon::ChevronRight, true)), Kind::Quiet, true, false).clicked() {
                self.open_page(Page::Bet, snap);
            }
            // Pausing stops the next prediction, never the one already open.
            if !paused && pill(ui, "Pause", Some((Icon::Pause, false)), Kind::Quiet, true, false).on_hover_text("No predictions until you resume").clicked() {
                self.set_paused(snap, true);
            }
        });
        self.update_row(ui, st.bet);

        if st.bet
            && let Some(m) = ticker::model(p) {
                ui.add_space(24.0);
                rule_here(ui);
                ui.add_space(24.0);
                if let Some(q) = &p.title {
                    label_strong(ui, q);
                    ui.add_space(16.0);
                }
                self.ticker.show(ui, &m, 120.0, GUTTER, false);
            }
        if st.refund {
            ui.add_space(16.0);
            self.hold_to_refund(ui);
        } else {
            self.hold_from = None;
        }

        ui.add_space(32.0);
        rule_here(ui);
        ui.add_space(24.0);
        label_strong(ui, "Recent games");
        ui.add_space(8.0);
        if snap.history.is_empty() {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
            paint_icon(ui, Icon::Clock, pos2(row.left() + 10.0, row.center().y), 20.0, FAINT);
            ui.painter().text(pos2(row.left() + 32.0, row.center().y), Align2::LEFT_CENTER, "Your games show up here", body(M), FAINT);
        }
        let now_ms = now() * 1000.0;
        for (i, g) in snap.history.iter().take(20).enumerate() {
            if i > 0 {
                rule_here(ui);
            }
            history_row(ui, g, now_ms);
        }
    }

    /// Refunds only after a deliberate 1.2 s hold, so a stray click can't.
    fn hold_to_refund(&mut self, ui: &mut Ui) {
        let t = ui.input(|i| i.time);
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), BTN_H), Sense::click());
        let down = resp.is_pointer_button_down_on();
        if !down {
            self.hold_from = None;
            self.hold_fired = false;
        } else if self.hold_from.is_none() && !self.hold_fired {
            self.hold_from = Some(t);
        }
        let progress = self.hold_from.map_or(0.0, |s| ((t - s) / HOLD_SECS).min(1.0) as f32);
        if progress >= 1.0 {
            self.bridge.send(Action::Refund);
            self.hold_from = None;
            self.hold_fired = true;
        }
        if self.hold_from.is_some() {
            ui.ctx().request_repaint();
        }
        let text = if self.hold_from.is_some() { "Keep holding" } else { "Hold to refund everyone" };
        paint_pill(ui, rect, &resp, text, Some((Icon::Undo, false)), Kind::Quiet, true, progress);
    }
}

fn history_row(ui: &mut Ui, g: &HistoryEntry, now_ms: f64) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    let mut word = match g.result.as_str() {
        "win" => "Won",
        "loss" => "Lost",
        _ => "Refunded",
    };
    if g.question.is_some() && g.result != "refund" {
        word = if g.result == "win" { "Yes" } else { "No" };
    }
    let ago = time_ago(now_ms - g.at as f64);
    let parts = [Some(word), g.question.as_ref().map(|_| g.queue.as_str()), g.note.as_deref(), Some(ago.as_str())];
    let detail = parts.iter().flatten().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
    let what = g.question.as_deref().unwrap_or(&g.queue);
    let p = ui.painter().clone();
    let mut right = row.right();
    if let Some(pts) = g.points.filter(|&n| n > 0) {
        let r = p.text(pos2(right, row.center().y), Align2::RIGHT_CENTER, ticker::compact(pts), body(M), DIM);
        paint_icon(ui, Icon::Coins, pos2(r.left() - 14.0, row.center().y), 16.0, DIM);
        right = r.left() - 32.0;
    }
    let clip = Rect::from_min_max(row.min, pos2(right, row.bottom()));
    let p = p.with_clip_rect(clip.intersect(p.clip_rect()));
    p.text(pos2(row.left(), row.center().y - 12.0), Align2::LEFT_CENTER, what, body(M), TEXT);
    p.text(pos2(row.left(), row.center().y + 12.0), Align2::LEFT_CENTER, detail, body(M), DIM);
}

fn time_ago(ms: f64) -> String {
    let m = (ms / 60_000.0).round() as i64;
    if m < 1 {
        return "just now".into();
    }
    if m < 60 {
        return format!("{m} min ago");
    }
    let h = (m as f64 / 60.0).round() as i64;
    if h == 1 { "1 hr ago".into() } else { format!("{h} hr ago") }
}

// ---------------------------------------------------------------- pages ---

const WINDOWS: [(u32, &str); 5] = [(60, "1m"), (120, "2m"), (180, "3m"), (300, "5m"), (600, "10m")];

impl App {
    fn settings_page(&mut self, ui: &mut Ui, snap: &Snapshot) {
        label_strong(ui, "Question");
        ui.add_space(8.0);
        let r = ui.add(
            egui::TextEdit::singleline(&mut self.title_edit)
                .char_limit(45)
                .font(body(M))
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(12, 12)),
        );
        if r.lost_focus() {
            self.commit_title();
        }
        ui.add_space(8.0);
        para(ui, "What chat sees on Win or lose bets.", FAINT);

        ui.add_space(24.0);
        label_strong(ui, "Answers");
        ui.add_space(8.0);
        let w = (ui.available_width() - 8.0) / 2.0;
        let mut done = false;
        ui.horizontal(|ui| {
            for (i, hint) in ["Win", "Lose"].into_iter().enumerate() {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.label_edit[i])
                        .char_limit(core_bot::store::LABEL_MAX)
                        .hint_text(hint)
                        .font(body(M))
                        // Includes the margin (measured: a 158px field for w - 24).
                        .desired_width(w)
                        .margin(egui::Margin::symmetric(12, 12)),
                );
                done |= r.lost_focus();
            }
        });
        if done {
            self.commit_labels();
        }
        ui.add_space(8.0);
        para(ui, "Kills and deaths bets always use Yes and No.", FAINT);

        ui.add_space(24.0);
        label_strong(ui, "Time to bet");
        ui.add_space(8.0);
        let sel = WINDOWS.iter().position(|(s, _)| *s == self.draft.window_secs);
        let labels: Vec<&str> = WINDOWS.iter().map(|(_, l)| *l).collect();
        if let Some(i) = segments(ui, "window", &labels, sel) {
            self.draft.window_secs = WINDOWS[i].0;
            self.save();
        }

        ui.add_space(24.0);
        label_strong(ui, "Games");
        ui.add_space(8.0);
        let mut changed = false;
        {
            let q = &mut self.draft.queues;
            for (label, v) in [
                ("Ranked Solo/Duo", &mut q.solo_duo),
                ("Ranked Flex", &mut q.flex),
                ("Normal games", &mut q.normals),
                ("ARAM", &mut q.aram),
                ("Custom games", &mut q.customs),
            ] {
                changed |= toggle_row(ui, label, v);
            }
        }
        if changed {
            self.save();
        }

        ui.add_space(24.0);
        label_strong(ui, "This PC");
        ui.add_space(8.0);
        let state = *self.autostart.lock().expect("autostart slot");
        match state {
            Some(fastframe_autostart::State::Unsupported) => para(ui, "Start with Windows isn't available for this copy.", FAINT),
            Some(st) => {
                let mut on = st.start().is_some();
                if toggle_row(ui, "Start with Windows", &mut on) {
                    *self.autostart.lock().expect("autostart slot") = Some(if on {
                        fastframe_autostart::State::On(fastframe_autostart::Start::Hidden)
                    } else {
                        fastframe_autostart::State::Off
                    });
                    self.set_autostart(on);
                }
                para(ui, "Opens minimized when you sign in, so it's never forgotten.", FAINT);
            }
            None => para(ui, "Checking Start with Windows", FAINT),
        }
        ui.add_space(8.0);
        let mut auto = self.draft.auto_update;
        if toggle_row(ui, "Get updates automatically", &mut auto) {
            self.draft.auto_update = auto;
            self.save();
        }
        para(ui, "Downloads new versions in the background. They install only when you restart.", FAINT);

        ui.add_space(24.0);
        rule_here(ui);
        ui.add_space(24.0);
        label_strong(ui, "Twitch");
        ui.add_space(8.0);
        if snap.twitch.connected {
            para(ui, &format!("Signed in as {}", snap.twitch.login), DIM);
            ui.add_space(16.0);
            let text = if self.disconnect_armed { "Click again to disconnect" } else { "Disconnect Twitch" };
            let resp = pill(ui, text, None, Kind::Quiet, true, true);
            if resp.clicked() {
                if self.disconnect_armed {
                    self.bridge.send(Action::DisconnectTwitch);
                    self.page = Page::Home;
                }
                self.disconnect_armed = !self.disconnect_armed;
            }
        } else {
            para(ui, "Not connected", DIM);
        }

        ui.add_space(24.0);
        rule_here(ui);
        ui.add_space(24.0);
        label_strong(ui, "Your data");
        ui.add_space(8.0);
        // Chat's points are on the line while a prediction is open.
        let live = status(snap).refund;
        let note = if live {
            "Refund or finish this prediction first."
        } else {
            "Signs out of Twitch, turns off Start with Windows and deletes your settings and history from this PC. Then the app closes."
        };
        para(ui, note, FAINT);
        ui.add_space(16.0);
        let text = if self.remove_armed { "Click again to remove everything" } else { "Remove all my data" };
        if pill(ui, text, None, Kind::Quiet, !live, true).clicked() {
            if self.remove_armed {
                self.bridge.send(Action::RemoveAllData);
            }
            self.remove_armed = !self.remove_armed;
        }

        ui.add_space(24.0);
        rule_here(ui);
        ui.add_space(24.0);
        label_strong(ui, "About");
        ui.add_space(8.0);
        para(ui, &format!("Version {}", env!("CARGO_PKG_VERSION")), DIM);
        ui.add_space(16.0);
        para(ui, "Found a bug? Copy the details, then send them with what happened.", FAINT);
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            if pill(ui, "Report a bug", Some((Icon::ChevronRight, true)), Kind::Quiet, true, false).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(BUG_REPORTS));
            }
            if pill(ui, "Copy details", None, Kind::Quiet, true, false).clicked() {
                ui.ctx().copy_text(bug_details());
                let t = ui.ctx().input(|i| i.time);
                self.toast = Some(("Copied the version and recent log".into(), t + TOAST_SECS));
            }
        });
        ui.add_space(24.0);
        // Required by Riot's developer policy, visible in the product:
        // https://developer.riotgames.com/policies/general ("Core Policies").
        para(ui, RIOT_DISCLAIMER, FAINT);
    }

    fn bet_page(&mut self, ui: &mut Ui) {
        para(ui, "What chat bets on when your next game starts.", DIM);
        ui.add_space(24.0);
        let sel = match self.draft.bet {
            Bet::Win => 0,
            Bet::Kills { .. } => 1,
            Bet::Deaths { .. } => 2,
        };
        if let Some(i) = segments(ui, "kind", &["Win", "Kills", "Deaths"], Some(sel))
            && i != sel {
                self.draft.bet = match i {
                    0 => Bet::Win,
                    1 => Bet::Kills { n: self.last_n.0 },
                    _ => Bet::Deaths { n: self.last_n.1 },
                };
                self.save();
            }

        if let Bet::Kills { n } | Bet::Deaths { n } = self.draft.bet {
            ui.add_space(24.0);
            let unit = if matches!(self.draft.bet, Bet::Kills { .. }) { "kills or more" } else { "deaths or more" };
            if let Some(next) = stepper(ui, n, unit) {
                self.draft.bet = match self.draft.bet {
                    Bet::Kills { .. } => {
                        self.last_n.0 = next;
                        Bet::Kills { n: next }
                    }
                    _ => {
                        self.last_n.1 = next;
                        Bet::Deaths { n: next }
                    }
                };
                self.save();
            }
        }

        ui.add_space(32.0);
        rule_here(ui);
        ui.add_space(24.0);
        para(ui, "Your chat sees", FAINT);
        ui.add_space(8.0);
        label_strong(ui, &self.draft.bet.title(&self.draft.title));
        ui.add_space(4.0);
        let [a, b] = self.draft.choices();
        para(ui, &format!("{a} or {b}"), DIM);
        ui.add_space(24.0);
        para(
            ui,
            "Starts with your next game. Kills and deaths come from the end-of-game screen; if they can't be read, everyone gets their points back.",
            FAINT,
        );
    }

    // -------------------------------------------------------- toast, overlay

    fn paint_toast(&mut self, ctx: &egui::Context) {
        let t = ctx.input(|i| i.time);
        let Some((text, until)) = self.toast.clone() else { return };
        if t >= until {
            self.toast = None;
            return;
        }
        egui::Area::new(Id::unique("toast"))
            .order(egui::Order::Tooltip)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::NONE.fill(theme::RAISED).corner_radius(14).inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
                    ui.label(RichText::new(text).font(body(M)).color(TEXT));
                });
            });
        ctx.request_repaint_after(Duration::from_secs_f64(until - t));
    }

    /// The stream overlay: its own window to capture in OBS. G switches a
    /// green background on for chroma key.
    fn overlay_window(&mut self, ctx: &egui::Context, snap: &Snapshot) {
        if !self.overlay {
            return;
        }
        let model = ticker::model(&snap.prediction);
        let (ticker, chroma, open) = (&mut self.overlay_ticker, &mut self.chroma, &mut self.overlay);
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("prediction-overlay"),
            egui::ViewportBuilder::default()
                .with_title("Prediction overlay")
                .with_inner_size([380.0, 330.0])
                .with_min_inner_size([260.0, 200.0]),
            |ui, _class| {
                if ui.input(|i| i.viewport().close_requested()) {
                    *open = false;
                }
                if ui.input(|i| i.key_pressed(Key::G)) {
                    *chroma = !*chroma;
                }
                let fill = if *chroma { Color32::from_rgb(0, 255, 0) } else { BG };
                egui::CentralPanel::default().frame(egui::Frame::NONE.fill(fill).inner_margin(16)).show(ui, |ui| match &model {
                    Some(m) => ticker.show(ui, m, 100.0, 16.0, true),
                    None => {
                        ui.label(RichText::new("No prediction right now").font(body(M)).color(FAINT));
                    }
                });
            },
        );
    }
}

// ------------------------------------------------------------- the demo ---

/// The setup screen's sample bet: a random walk.
struct Demo {
    share: f32,
    series: Vec<f32>,
    first: Side,
    second: Side,
    seed: u64,
    last: f64,
}

impl Demo {
    fn new() -> Self {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0x9e37_79b9, |d| d.as_nanos() as u64) | 1;
        let mut d = Self {
            share: 56.0,
            series: Vec::new(),
            first: Side { label: "Win".into(), users: 12, points: 11_800 },
            second: Side { label: "Lose".into(), users: 9, points: 8_200 },
            seed,
            last: f64::NEG_INFINITY,
        };
        for _ in 0..12 {
            d.step();
        }
        d
    }

    /// xorshift64: a uniform value in [0, 1).
    fn random(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.seed = x;
        (x >> 40) as f32 / (1u64 << 24) as f32
    }

    fn step(&mut self) {
        self.share = (self.share + (self.random() - 0.45) * 9.0).clamp(30.0, 80.0);
        self.series.push((self.share * 10.0).round() / 10.0);
        if self.series.len() > 20 {
            self.series.remove(0);
        }
        let total = self.first.points + self.second.points + (200.0 + self.random() * 800.0).round() as u64;
        self.first.points = (total as f32 * self.share / 100.0).round() as u64;
        self.second.points = total - self.first.points;
        self.first.users += u64::from(self.random() < 0.5);
        self.second.users += u64::from(self.random() < 0.4);
    }

    fn model(&self) -> Model {
        Model { open: true, result: None, first: self.first.clone(), second: self.second.clone(), series: self.series.clone() }
    }
}

// -------------------------------------------------------------- widgets ---

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// White, for the one thing to do next.
    Primary,
    /// A graphite tone shift.
    Quiet,
}

fn heading(ui: &mut Ui, s: &str) {
    ui.add(egui::Label::new(RichText::new(s).font(bold(L)).color(TEXT)).wrap());
}
fn label_strong(ui: &mut Ui, s: &str) {
    ui.add(egui::Label::new(RichText::new(s).font(bold(M)).color(TEXT)).wrap());
}
fn para(ui: &mut Ui, s: &str, color: Color32) {
    ui.add(egui::Label::new(RichText::new(s).font(body(M)).color(color)).wrap());
}
fn rule_here(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    theme::rule(ui.painter(), r.top(), r.left(), r.right());
}

fn paint_icon(ui: &Ui, icon: Icon, center: egui::Pos2, size: f32, tint: Color32) {
    icon.image(tint, size).paint_at(ui, Rect::from_center_size(center, Vec2::splat(size)));
}

fn gradient(rect: Rect, top: Color32, bottom: Color32) -> Shape {
    let mut m = egui::Mesh::default();
    m.colored_vertex(rect.left_top(), top);
    m.colored_vertex(rect.right_top(), top);
    m.colored_vertex(rect.right_bottom(), bottom);
    m.colored_vertex(rect.left_bottom(), bottom);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    Shape::mesh(m)
}

fn icon_button(ui: &mut Ui, rect: Rect, id: &str, icon: Icon, tip: &str) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(10), wash(0.08));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    paint_icon(ui, icon, rect.center(), 20.0, if resp.hovered() { TEXT } else { DIM });
    resp.on_hover_text(tip)
}

/// An icon, before the label or (`true`) after it.
type PillIcon = Option<(Icon, bool)>;

fn pill_size(ui: &Ui, text: &str, icon: bool) -> Vec2 {
    let w = ui.painter().layout_no_wrap(text.to_owned(), bold(M), TEXT).size().x;
    vec2(w + 40.0 + if icon { 28.0 } else { 0.0 }, BTN_H)
}

fn pill(ui: &mut Ui, text: &str, icon: PillIcon, kind: Kind, enabled: bool, full: bool) -> Response {
    let mut size = pill_size(ui, text, icon.is_some());
    if full {
        size.x = ui.available_width();
    }
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    paint_pill(ui, rect, &resp, text, icon, kind, enabled, 0.0);
    resp
}

/// A pill at the right end of `row`.
fn pill_in(ui: &mut Ui, row: Rect, id: &str, text: &str, kind: Kind) -> Response {
    let size = pill_size(ui, text, false);
    let rect = Rect::from_min_size(pos2(row.right() - size.x, row.center().y - size.y / 2.0), size);
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    paint_pill(ui, rect, &resp, text, None, kind, true, 0.0);
    resp
}

#[allow(clippy::too_many_arguments)]
fn paint_pill(ui: &Ui, rect: Rect, resp: &Response, text: &str, icon: PillIcon, kind: Kind, enabled: bool, progress: f32) {
    // Painted by hand, so name it for screen readers the way egui's Button does.
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
    let p = ui.painter();
    let hover = enabled && resp.hovered();
    let down = enabled && resp.is_pointer_button_down_on();
    let (fill, ink) = match (kind, enabled) {
        (_, false) => (wash(0.06), FAINT),
        (Kind::Primary, true) => (if down { DIM } else if hover { theme::lerp_color(TEXT, DIM, 0.35) } else { TEXT }, ON_LIGHT),
        (Kind::Quiet, true) => (wash(if down { 0.16 } else if hover { 0.12 } else { 0.08 }), TEXT),
    };
    let radius = CornerRadius::same((rect.height() / 2.0) as u8);
    p.rect_filled(rect, radius, fill);
    if progress > 0.0 {
        let done = Rect::from_min_max(rect.min, pos2(rect.left() + rect.width() * progress, rect.bottom()));
        p.with_clip_rect(done.intersect(p.clip_rect())).rect_filled(rect, radius, wash(0.16));
    }
    let galley = p.layout_no_wrap(text.to_owned(), bold(M), ink);
    let iw = if icon.is_some() { 28.0 } else { 0.0 };
    let x0 = rect.center().x - (iw + galley.size().x) / 2.0;
    let y = rect.center().y;
    match icon {
        Some((i, false)) => {
            paint_icon(ui, i, pos2(x0 + 10.0, y), 20.0, ink);
            p.galley(pos2(x0 + iw, y - galley.size().y / 2.0), galley, ink);
        }
        Some((i, true)) => {
            let w = galley.size().x;
            p.galley(pos2(x0, y - galley.size().y / 2.0), galley, ink);
            paint_icon(ui, i, pos2(x0 + w + 18.0, y), 20.0, ink);
        }
        None => p.galley(pos2(x0, y - galley.size().y / 2.0), galley, ink),
    }
    if hover {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

/// A setup step: icon, title and a line under it. Returns the row, for what
/// goes at its right end.
fn step_row(ui: &mut Ui, icon: Icon, title: &str, sub: &str) -> Rect {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 80.0), Sense::hover());
    let y = row.center().y;
    paint_icon(ui, icon, pos2(row.left() + 10.0, y - 12.0), 20.0, TEXT);
    let p = ui.painter();
    p.text(pos2(row.left() + 36.0, y - 12.0), Align2::LEFT_CENTER, title, bold(M), TEXT);
    p.text(pos2(row.left() + 36.0, y + 12.0), Align2::LEFT_CENTER, sub, body(M), DIM);
    row
}

fn done_mark(ui: &Ui, row: Rect, text: &str, on: bool) {
    let color = if on { TEXT } else { FAINT };
    let r = ui.painter().text(pos2(row.right(), row.center().y - 12.0), Align2::RIGHT_CENTER, text, body(M), color);
    if on {
        paint_icon(ui, Icon::Check, pos2(r.left() - 14.0, r.center().y), 16.0, TEXT);
    }
}

/// Equal segments in one row; returns the one clicked.
fn segments(ui: &mut Ui, id: &str, labels: &[&str], selected: Option<usize>) -> Option<usize> {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    ui.painter().rect_filled(row, CornerRadius::same(14), wash(0.06));
    let w = row.width() / labels.len() as f32;
    let mut clicked = None;
    for (i, label) in labels.iter().enumerate() {
        let cell = Rect::from_min_size(pos2(row.left() + w * i as f32, row.top()), vec2(w, row.height())).shrink(3.0);
        let resp = ui.interact(cell, ui.scope_id().with(id).with(i), Sense::click());
        let on = selected == Some(i);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, *label));
        if on {
            ui.painter().rect_filled(cell, CornerRadius::same(11), TEXT);
        } else if resp.hovered() {
            ui.painter().rect_filled(cell, CornerRadius::same(11), wash(0.08));
        }
        if resp.hovered() && !on {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.painter().text(cell.center(), Align2::CENTER_CENTER, *label, if on { bold(M) } else { body(M) }, if on { ON_LIGHT } else { DIM });
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// A label and a switch; the whole row toggles. Returns whether it changed.
fn toggle_row(ui: &mut Ui, label: &str, value: &mut bool) -> bool {
    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
    if resp.clicked() {
        *value = !*value;
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *value, label));
    let t = ui.ctx().animate_bool_with_time(resp.id, *value, 0.15);
    let p = ui.painter();
    p.text(row.left_center(), Align2::LEFT_CENTER, label, body(M), TEXT);
    let track = Rect::from_min_size(pos2(row.right() - 44.0, row.center().y - 13.0), vec2(44.0, 26.0));
    p.rect_filled(track, CornerRadius::same(13), theme::lerp_color(wash(0.16), TEXT, t));
    let knob_x = egui::lerp(track.left() + 13.0..=track.right() - 13.0, t);
    p.circle_filled(pos2(knob_x, track.center().y), 9.0, theme::lerp_color(DIM, ON_LIGHT, t));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// − N+ +, clamped to the bet range. Returns the new count when it changed.
fn stepper(ui: &mut Ui, n: u8, unit: &str) -> Option<u8> {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    let mut next = None;
    for (i, (icon, delta, tip)) in [(Icon::Minus, -1i16, "Fewer"), (Icon::Plus, 1, "More")].into_iter().enumerate() {
        let at = if i == 0 { row.left() } else { row.right() - 48.0 };
        let b = Rect::from_min_size(pos2(at, row.center().y - 24.0), Vec2::splat(48.0));
        let v = (i16::from(n) + delta).clamp(i16::from(BET_N_MIN), i16::from(BET_N_MAX)) as u8;
        let enabled = v != n;
        let resp = ui.interact(b, ui.scope_id().with(("step", i)), if enabled { Sense::click() } else { Sense::hover() });
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
        ui.painter().rect_filled(b, CornerRadius::same(24), wash(if enabled && resp.hovered() { 0.12 } else { 0.06 }));
        paint_icon(ui, icon, b.center(), 20.0, if enabled { TEXT } else { FAINT });
        if enabled && resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() && enabled {
            next = Some(v);
        }
        let _ = resp.on_hover_text(tip);
    }
    ui.painter().text(row.center(), Align2::CENTER_CENTER, format!("{n}"), bold(XL), TEXT);
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    ui.painter().text(r.center(), Align2::CENTER_CENTER, unit, body(M), FAINT);
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    fn totals(win: u64, lose: u64) -> Vec<OutcomeTotal> {
        vec![
            OutcomeTotal { title: "Win".into(), users: win, points: win * 100 },
            OutcomeTotal { title: "Lose".into(), users: lose, points: lose * 100 },
        ]
    }

    #[test]
    fn the_result_line_never_claims_a_payout_nobody_got() {
        assert_eq!(paid_line(Some(&totals(0, 7)), "Win"), "Nobody picked Win");
        assert_eq!(paid_line(Some(&totals(3, 0)), "Win"), "Paid 3 viewers who picked Win");
        assert_eq!(paid_line(Some(&totals(1, 0)), "Win"), "Paid 1 viewer who picked Win");
        // Totals never arrived: say nothing we can't back up with a count.
        assert_eq!(paid_line(None, "Lose"), "Paid everyone who picked Lose");
    }
}
