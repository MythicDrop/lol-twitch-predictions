//! The window: a drawn title bar, three screens (setup, the Twitch code, the
//! main screen), the Settings and Next game pages, a toast, and the stream
//! overlay window. Words and flow carried over from the Tauri app's web UI.

use crate::board::{self, Board, Phase, Scoreboard, Side};
use crate::emoji::{Emoji, Slot};
use crate::theme::{self, body, bold, wash, Look, DIM, GUTTER, L, M, ON_LIGHT, TEXT, XL};
use crate::update::Shown;
use crate::when;
use crate::{Bridge, Icon};
use core_bot::app::{now, Action, LoginView, Snapshot};
use core_bot::bot::HistoryEntry;
use core_bot::store::{AppSettings, Bet, Icons, Palette, BET_N_MAX, BET_N_MIN, ICON_MAX};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Id, Key, Rect, Response, RichText, Sense, Ui, UiBuilder, Vec2};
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

/// One page inside Settings, opened from its list.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Colors,
    Icons,
    Prediction,
    Games,
    Pc,
    Twitch,
    Data,
    About,
}

impl Section {
    fn title(self) -> &'static str {
        match self {
            Section::Colors => "Colors",
            Section::Icons => "Icons",
            Section::Prediction => "Question and answers",
            Section::Games => "Games",
            Section::Pc => "Startup and updates",
            Section::Twitch => "Twitch",
            Section::Data => "Your data",
            Section::About => "About",
        }
    }

    /// Its picture in the list, from Windows' colour emoji.
    fn emoji(self) -> &'static str {
        match self {
            Section::Colors => "🎨",
            Section::Icons => "😎",
            Section::Prediction => "💬",
            Section::Games => "⚔️",
            Section::Pc => "💻",
            Section::Twitch => "📺",
            Section::Data => "🗑️",
            Section::About => "ℹ️",
        }
    }
}

pub struct App {
    bridge: Bridge,
    snap: Option<Snapshot>,
    page: Page,
    /// Inside Settings: the page open, or the list when none.
    section: Option<Section>,
    /// What the open page edits; sent whole on every change.
    draft: AppSettings,
    title_edit: String,
    disconnect_armed: bool,
    remove_armed: bool,
    /// The last kills and deaths counts picked, so switching back keeps them.
    last_n: (u8, u8),
    board: Scoreboard,
    sample: Scoreboard,
    /// The small card beside Custom's pickers.
    custom_sample: Scoreboard,
    demo: Demo,
    /// The overlay shows the moving sample card, for placing it in OBS.
    /// Turns itself off when a real prediction starts.
    overlay_sample: bool,
    /// Updated since the last run: this version, until the banner is closed.
    whats_new: Option<String>,
    /// The notification-area icon; `None` when Windows gave none, and then
    /// closing the window quits, as before.
    tray: Option<fastframe_tray::Tray>,
    /// Hidden to the tray (closed while the tray is up).
    hidden: bool,
    /// Quit from the tray: the next close really closes.
    quitting: bool,
    /// Made the first time a notification is due.
    notifier: Option<fastframe_notifications::Client>,
    /// The prediction state last seen, to notify on a change.
    notified_state: &'static str,
    hold_from: Option<f64>,
    hold_fired: bool,
    toast: Option<(String, f64)>,
    notice_id: u64,
    overlay: bool,
    overlay_board: Scoreboard,
    chroma: bool,
    /// Answer labels being typed in Settings.
    label_edit: [String; 2],
    /// A custom colour changed while its picker is open: saved a moment
    /// later, not on every frame of the drag.
    colors_changed: Option<f64>,
    /// Icons being typed in Settings, in `Slot::ALL` order.
    icon_edit: [String; 8],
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
    // The app's old name on purpose: Windows keeps the login entry under it
    // (fastframe-autostart, windows.rs), so a new name would strand entries
    // already made, and the app could no longer turn them off.
    fastframe_autostart::Autostart::new(core_bot::app::APP_ID, "Auto Predictions for League")
}

impl App {
    pub fn new(bridge: Bridge, start: Start) -> Self {
        Self {
            bridge,
            snap: None,
            page: Page::Home,
            section: None,
            draft: AppSettings::default(),
            title_edit: String::new(),
            disconnect_armed: false,
            remove_armed: false,
            last_n: BET_DEFAULT_N,
            board: Scoreboard::default(),
            sample: Scoreboard::default(),
            custom_sample: Scoreboard::default(),
            demo: Demo::new(),
            overlay_sample: false,
            whats_new: None,
            tray: None,
            hidden: false,
            quitting: false,
            notifier: None,
            notified_state: "",
            hold_from: None,
            hold_fired: false,
            toast: None,
            notice_id: 0,
            overlay: false,
            overlay_board: Scoreboard::default(),
            chroma: false,
            label_edit: [String::new(), String::new()],
            colors_changed: None,
            icon_edit: Default::default(),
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
                // After an update, say so once. A first install has nothing to compare.
                let version = env!("CARGO_PKG_VERSION");
                if s.settings.last_version != version {
                    if !s.settings.last_version.is_empty() {
                        self.whats_new = Some(version.to_string());
                    }
                    self.bridge.send(Action::SeenVersion(version.to_string()));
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
            Shown::Ready(v) if live_bet => para(ui, &format!("Version {v} is ready. Restart after this prediction to update."), ink_dim()),
            Shown::Ready(v) => {
                para(ui, &format!("Version {v} is ready."), ink_dim());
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
                para(ui, &format!("Version {version} is out. This copy can't update itself."), ink_dim());
                ui.add_space(8.0);
                if pill(ui, "Download", Some((Mark::Icon(Icon::ExternalLink), true)), Kind::Quiet, true, false).clicked() {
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
        self.icon_edit = self.draft.icons.clone().all_mut().map(|s| s.clone());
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
        self.section = None;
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

    /// The palette: the one being picked while Settings is open.
    fn look(&self, snap: &Snapshot) -> Look {
        Look::of(if self.page == Page::Settings { &self.draft.colors } else { &snap.settings.colors })
    }

    /// The icons: the ones being picked while Settings is open.
    fn icons(&self, snap: &Snapshot) -> Icons {
        if self.page == Page::Settings { self.draft.icons.clone() } else { snap.settings.icons.clone() }
    }

    fn set_paused(&self, snap: &Snapshot, paused: bool) {
        self.bridge.send(Action::SaveSettings(Box::new(AppSettings { paused, ..snap.settings.clone() })));
    }

    fn commit_labels(&mut self) {
        let next = AppSettings { labels: self.label_edit.clone(), ..self.draft.clone() }.sanitized();
        self.label_edit = next.labels.clone();
        if next.labels != self.draft.labels {
            self.draft.labels = next.labels;
            self.save();
        }
    }

    /// Back: from a Settings page to its list, otherwise home.
    fn close_page(&mut self) {
        if self.page == Page::Settings {
            self.commit_title();
            self.commit_labels();
            // A colour picked just now, before its short wait ran out.
            if self.colors_changed.take().is_some() {
                self.save();
            }
            if self.section.take().is_some() {
                self.disconnect_armed = false;
                self.remove_armed = false;
                return;
            }
        }
        self.page = Page::Home;
    }

    fn save(&self) {
        self.bridge.send(Action::SaveSettings(Box::new(self.draft.clone())));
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
    /// Clear, for every window: the overlay is see-through around its card.
    /// The main window paints its own background over all of itself.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    /// Runs every frame, also while the window is minimized or hidden in the
    /// tray (eframe then skips `ui`): the snapshot, the tray, closing to the
    /// tray, and the notifications (fastframe-shell's docs, "Decide to hide
    /// in `logic`").
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.refresh(ctx);
        if self.tray.is_none() && self.snap.is_some() {
            let bridge_ctx = self.bridge.ctx.clone();
            self.tray = crate::tray::spawn(move || {
                if let Some(c) = bridge_ctx.lock().ok().and_then(|c| c.clone()) {
                    c.request_repaint();
                }
            });
            if self.tray.is_none() {
                // Tried once; closing quits, as without a tray.
                self.quitting = true;
            }
        }
        let tray_up = self.tray.as_ref().is_some_and(fastframe_tray::Tray::is_shown);
        let mut show = self.bridge.show.swap(false, Ordering::Relaxed);
        match self.tray.as_ref().and_then(crate::tray::asks) {
            Some(crate::tray::Ask::Show) => show = true,
            Some(crate::tray::Ask::Quit) => {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            None => {}
        }
        if std::mem::take(&mut self.start_minimized) {
            if tray_up {
                self.hidden = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
        }
        // Closing hides to the tray, so predictions keep running; Quit is in its menu.
        if ctx.input(|i| i.viewport().close_requested()) && tray_up && !self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.hidden = true;
        }
        if show {
            self.hidden = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        self.notify_change();
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let Some(snap) = self.snap.clone() else {
            ui.painter().rect_filled(ui.max_rect(), 0, theme::NEUTRAL.page[0]);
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
        let look = self.look(&snap);
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(look.page[0])).show(ui, |ui| self.window(ui, &snap, &look));
        self.paint_toast(&ctx);
        self.overlay_window(&ctx, &snap, &look);
    }
}

// --------------------------------------------------------------- window ---

impl App {
    fn window(&mut self, ui: &mut Ui, snap: &Snapshot, look: &Look) {
        // Words that read on this palette's window, for everything on it.
        let _words = theme::words_on(&look.page);
        let full = ui.max_rect();
        ui.painter().add(theme::vertical(full, look.page[0], look.page[1]));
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

        // Words only off the main screen, where the card says it all.
        let crumb = match (self.page, &snap.login, snap.onboarded) {
            (Page::Settings, ..) => self.section.map_or("Settings", Section::title),
            (Page::Bet, ..) => "Next game",
            (_, Some(_), _) => "Approve on Twitch",
            _ => "",
        };
        self.header(ui, header, snap, crumb, look);

        let body_rect = Rect::from_min_max(pos2(full.left(), header.bottom()), full.max);
        ui.scope_builder(UiBuilder::new().max_rect(body_rect), |ui| {
            // Each page keeps its own scroll, so a page opens at its top.
            let scroll = (self.page as u8, self.section.map(|s| s as u8));
            egui::ScrollArea::vertical().id_salt(scroll).auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin { left: GUTTER as i8, right: GUTTER as i8, top: 8, bottom: 32 })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        match (self.page, &snap.login) {
                            (Page::Settings, _) => self.settings_page(ui, snap, look),
                            (Page::Bet, _) => self.bet_page(ui, snap),
                            (_, Some(login)) => self.code_screen(ui, login),
                            _ if !snap.onboarded => self.setup_screen(ui, snap, look),
                            _ => self.main_screen(ui, snap, look),
                        }
                    });
            });
        });

        fastframe_titlebar::controls(
            ui,
            &fastframe_titlebar::Style { icon: ink_dim(), button: look.page[0], header_height: HEADER },
            &fastframe_titlebar::Labels::default(),
        );
        fastframe_titlebar::resize(ui);
    }

    fn header(&mut self, ui: &mut Ui, r: Rect, snap: &Snapshot, crumb: &str, look: &Look) {
        let fp = fastframe_titlebar::footprint(ui.ctx(), HEADER);
        let y = r.center().y;
        let mut x = r.left() + 12.0 + fp.left;

        if self.page != Page::Home {
            let b = Rect::from_min_size(pos2(x, y - 16.0), Vec2::splat(32.0));
            if icon_button(ui, b, "back", Icon::ArrowLeft, "Back").clicked() {
                self.close_page();
            }
            x += 40.0;
        } else {
            // The app's name, where the back arrow sits on other pages.
            let name = theme::text(ui.painter(), pos2(x + 2.0, y), Align2::LEFT_CENTER, "Mythic Guess", bold(M), ink_text());
            x = name.right() + 12.0;
        }

        // Right end, beside the caption buttons: the overlay as a word with
        // its light, then Settings.
        let mut rx = r.right() - fp.right - 8.0;
        let home = self.page == Page::Home && snap.onboarded && snap.login.is_none();
        if home {
            rx -= 32.0;
            let b = Rect::from_min_size(pos2(rx, y - 16.0), Vec2::splat(32.0));
            if header_pill(ui, b, "settings", None, Some(Emoji::Gear), None, "Settings").clicked() {
                self.open_page(Page::Settings, snap);
            }
            let w = ui.painter().layout_no_wrap("Overlay".into(), bold(15.0), TEXT).size().x + 14.0 * 2.0 + 15.0;
            rx -= 8.0 + w;
            let b = Rect::from_min_size(pos2(rx, y - 16.0), vec2(w, 32.0));
            let hidden = overlay_hidden(snap).filter(|_| !self.overlay_sample);
            let tip = match (self.overlay, hidden) {
                (false, _) => "Open the stream overlay".to_string(),
                (true, Some(why)) => format!("Hidden on stream until {why}. Click to close it."),
                (true, None) if self.overlay_sample => "Showing a sample card. Click to close the overlay.".to_string(),
                (true, None) => "Close the stream overlay".to_string(),
            };
            let light = match (self.overlay, hidden) {
                (false, _) => look.dim.gamma_multiply(0.6),
                (true, Some(_)) => theme::WARN,
                (true, None) => theme::LIVE,
            };
            if header_pill(ui, b, "overlay", Some("Overlay"), None, Some(light), &tip).clicked() {
                self.overlay = !self.overlay;
            }
        }

        if !crumb.is_empty() {
            let p = ui.painter().with_clip_rect(Rect::from_min_max(pos2(x, r.top()), pos2(rx - 8.0, r.bottom())));
            theme::text(&p, pos2(x, y), Align2::LEFT_CENTER, crumb, bold(M), ink_text());
        }
    }
}

// ---------------------------------------------------------------- setup ---

impl App {
    fn setup_screen(&mut self, ui: &mut Ui, snap: &Snapshot, look: &Look) {
        heading(ui, "Let chat predict every game.");
        ui.add_space(8.0);
        para(ui, "It opens, locks and pays out by itself.", ink_dim());
        ui.add_space(24.0);

        // A sample bet that moves like a live one, only while the window
        // has focus.
        let t = ui.input(|i| i.time);
        if ui.input(|i| i.viewport().focused.unwrap_or(true)) {
            ui.ctx().request_repaint_after(self.demo.advance(t));
        }
        let b = self.demo.board();
        let rect = card_rect(ui, 0.78, &b);
        self.sample.show(ui, rect, &b, look, &snap.settings.icons);
        ui.add_space(16.0);

        let tw = &snap.twitch;
        let sub = if tw.connected { format!("Signed in as {}", tw.login) } else { "For Affiliates and Partners".into() };
        let row = step_row(ui, Mark::Icon(Icon::Twitch), "Connect Twitch", &sub);
        if tw.connected {
            done_mark(ui, row, "Connected", true);
        } else if pill_in(ui, row, "connect", "Connect", Kind::Quiet).clicked() {
            self.bridge.send(Action::StartTwitchLogin);
        }
        rule_here(ui);
        let sub = if snap.league_connected { "Client found" } else { "Detected when it opens" };
        let row = step_row(ui, Mark::Emoji(Emoji::Swords), "Open League", sub);
        done_mark(ui, row, if snap.league_connected { "Found" } else { "Not open" }, snap.league_connected);

        ui.add_space(24.0);
        if pill(ui, "Start", None, Kind::Primary, tw.connected, true).clicked() {
            self.bridge.send(Action::FinishOnboarding);
        }
        if !tw.connected {
            ui.add_space(12.0);
            para(ui, "Connect Twitch to start.", ink_faint());
        }
    }

    fn code_screen(&mut self, ui: &mut Ui, login: &LoginView) {
        heading(ui, "Approve on Twitch");
        ui.add_space(8.0);
        para(ui, "Open Twitch, sign in, and enter this code. You only do this once.", ink_dim());
        ui.add_space(32.0);

        let chars: Vec<char> = login.user_code.chars().collect();
        let shown = if chars.len() == 8 {
            format!("{} {}", chars[..4].iter().collect::<String>(), chars[4..].iter().collect::<String>())
        } else {
            login.user_code.clone()
        };
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        let r = theme::text(ui.painter(), row.left_center(), Align2::LEFT_CENTER, shown, bold(XL), ink_text());
        let copy = Rect::from_center_size(pos2(r.right() + 32.0, row.center().y), Vec2::splat(40.0));
        if icon_button(ui, copy, "copy", Icon::Copy, "Copy the code").clicked() {
            ui.ctx().copy_text(login.user_code.clone());
            self.say(ui, "Code copied");
        }
        ui.add_space(16.0);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        paint_icon(ui, Icon::Hourglass, pos2(row.left() + 10.0, row.center().y), 20.0, ink_dim());
        theme::text(ui.painter(), pos2(row.left() + 32.0, row.center().y), Align2::LEFT_CENTER, "Waiting for you to approve on Twitch", body(M), ink_dim());

        ui.add_space(32.0);
        let url = login.verification_uri.clone();
        let safe = ["https://www.twitch.tv/", "https://twitch.tv/", "https://id.twitch.tv/"].iter().any(|p| url.starts_with(p));
        if pill(ui, "Open Twitch", Some((Mark::Icon(Icon::ExternalLink), false)), Kind::Primary, safe, true).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
        ui.add_space(8.0);
        if pill(ui, "Back", None, Kind::Quiet, true, true).clicked() {
            self.bridge.send(Action::CancelTwitchLogin);
        }
    }
}

// ----------------------------------------------------------------- main ---

/// What the app is doing, when no bet is on the card: the card's pill word,
/// a line under it, and what else shows.
struct Status {
    word: &'static str,
    note: Option<String>,
    /// All set, waiting for the next game to load.
    waiting: bool,
    /// A prediction is open, locked or being checked.
    live: bool,
}

fn status(snap: &Snapshot) -> Status {
    let p = &snap.prediction;
    let s = |word, note: Option<String>| Status { word, note, waiting: false, live: false };
    // The alert at the top says what to do; the card just says why it's still.
    if snap.twitch.expired {
        return s("Signed out", Some("Sign back in to Twitch above".into()));
    }
    if !snap.twitch.connected {
        return s("No Twitch", Some("Connect Twitch above to start".into()));
    }
    if !snap.league_connected {
        return s("Open League", Some("Predictions start once League is running".into()));
    }
    if snap.settings.paused && matches!(p.state, "idle" | "skipped") {
        return s("Paused", None);
    }
    if snap.skip_next && matches!(p.state, "idle" | "skipped") {
        return s("Skipping", Some("Your next game gets no prediction".into()));
    }
    match p.state {
        "open" | "locked" | "awaiting" => Status { live: true, ..s("", None) },
        "won" | "lost" => s("", None),
        "refunded" => s("", p.reason.clone()),
        "skipped" => s("Skipped", Some(p.reason.clone().unwrap_or_else(|| "This mode is off in Settings".into()))),
        "manual" => s("Your own prediction", Some("End it on Twitch to resume".into())),
        _ => Status { waiting: true, ..s("Waiting", Some("Opens at your next champ select".into())) },
    }
}

/// The card for the snapshot: the live bet, or the next one waiting.
/// Why the overlay shows nothing right now, as "until …" words for the
/// Overlay pill's tooltip; `None` when chat can see a card.
fn overlay_hidden(snap: &Snapshot) -> Option<&'static str> {
    let p = &snap.prediction;
    if !matches!(p.state, "idle" | "skipped" | "manual") {
        // A bet is running or just ended: always show it.
        return None;
    }
    if snap.twitch.expired {
        Some("you sign back in to Twitch")
    } else if !snap.twitch.connected {
        Some("you connect Twitch")
    } else if !snap.league_connected {
        Some("League is open")
    } else if snap.settings.paused {
        Some("you resume predictions")
    } else if snap.skip_next {
        Some("the game you're skipping is over")
    } else if p.state == "skipped" {
        Some("a game mode that's on in Settings starts")
    } else if p.state == "manual" {
        Some("your own prediction ends")
    } else {
        None
    }
}

/// The overlay's card, for chat: the live bet or its result as in the app;
/// between games a "next game" teaser with the coming question; nothing when
/// no bet is coming, so setup problems never show on stream.
fn overlay_board_of(snap: &Snapshot) -> Option<Board> {
    if overlay_hidden(snap).is_some() {
        return None;
    }
    let mut b = board_of(snap);
    if b.phase == Phase::Idle {
        b.word = "Next game".into();
        b.note = Some(if snap.settings.surprise { "A surprise question".into() } else { snap.settings.bet.title(&snap.settings.title) });
        b.waiting = true;
    }
    Some(b)
}

fn board_of(snap: &Snapshot) -> Board {
    let p = &snap.prediction;
    let st = status(snap);
    let phase = match p.state {
        "open" => {
            let secs_left = p.closes_at.map_or(0, |c| ((c as f64 / 1000.0) - now()).max(0.0).ceil() as u64);
            Phase::Open { secs_left }
        }
        "locked" => Phase::Locked,
        "awaiting" => Phase::Checking,
        "won" => Phase::Final { first_won: true },
        "lost" => Phase::Final { first_won: false },
        "refunded" => Phase::Refunded,
        _ => Phase::Idle,
    };
    let (kind, n) = if phase == Phase::Idle {
        match snap.settings.bet {
            Bet::Win => (board::Kind::Win, None),
            Bet::Kills { n } => (board::Kind::Kills, Some(u32::from(n))),
            Bet::Deaths { n } => (board::Kind::Deaths, Some(u32::from(n))),
        }
    } else {
        board::kind_of(p.title.as_deref())
    };
    let idle = phase == Phase::Idle;
    Board {
        // Idle: the question the next prediction will ask.
        title: if idle { Some(snap.settings.bet.title(&snap.settings.title)) } else { p.title.clone() },
        kind,
        n,
        sides: if idle { None } else { board::sides(p) },
        stat: p.stat,
        word: st.word.into(),
        note: st.note,
        waiting: st.waiting,
        phase,
    }
}

/// This project's releases, for What's new.
const RELEASES: &str = "https://github.com/MythicDrop/lol-twitch-predictions/releases";

/// Where bug reports go.
const BUG_REPORTS: &str = "https://x.com/mythicgodx";

const RIOT_DISCLAIMER: &str = "Mythic Guess isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.";

/// What Copy details puts on the clipboard. The log holds no tokens.
fn bug_details() -> String {
    format!("Mythic Guess {}\n\nRecent log:\n{}", env!("CARGO_PKG_VERSION"), core_bot::log::tail(40))
}

/// Surprise me's picture.
const SURPRISE: &str = "🎲";

fn bet_short(b: &Bet) -> String {
    match b {
        Bet::Win => "Win or lose".into(),
        Bet::Kills { n } => format!("{n}+ kills"),
        Bet::Deaths { n } => format!("{n}+ deaths"),
    }
}

impl App {
    fn main_screen(&mut self, ui: &mut Ui, snap: &Snapshot, look: &Look) {
        let st = status(snap);
        let b = board_of(snap);
        if matches!(b.phase, Phase::Open { .. }) {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        self.twitch_alert(ui, snap, look);
        self.whats_new_banner(ui, look);
        let rect = card_rect(ui, 1.0, &b);
        self.board.show(ui, rect, &b, look, &snap.settings.icons);
        ui.add_space(16.0);

        if st.live {
            self.hold_to_refund(ui, look);
            ui.add_space(16.0);
        } else {
            self.hold_from = None;
            // While the overlay is open: a sample card on it, to place it in OBS.
            if self.overlay {
                let text = if self.overlay_sample { "Stop the overlay sample" } else { "Show a sample on the overlay" };
                if pill(ui, text, None, Kind::Quiet, true, true).on_hover_text("A moving sample card, to place the overlay in OBS. It stops by itself when a prediction opens.").clicked() {
                    self.overlay_sample = !self.overlay_sample;
                }
                ui.add_space(16.0);
            }
        }

        // The next game's bet, and Pause. Pausing stops the next prediction,
        // never the one already open.
        self.next_game(ui, snap, look);
        self.update_row(ui, st.live);

        // Recent games, one group per stream: a gap of SESSION_GAP_MS starts
        // a new one. Each group's header says when, and how it went.
        let games = snap.history.iter().take(20).collect::<Vec<_>>();
        let today = when::local((now() * 1000.0) as u64);
        let mut start = 0;
        while start < games.len() {
            let mut end = start + 1;
            while end < games.len() && games[end - 1].at.saturating_sub(games[end].at) < SESSION_GAP_MS {
                end += 1;
            }
            let session = &games[start..end];
            ui.add_space(24.0);
            session_header(ui, session, today, &snap.settings.icons);
            ui.add_space(8.0);
            for g in session {
                history_row(ui, g, &snap.settings.icons);
                ui.add_space(8.0);
            }
            start = end;
        }
    }

    /// One panel: the next game's bet (opens its page) and a round Pause,
    /// or Play while paused.
    /// A notification when a prediction opens and when it ends, if turned on.
    fn notify_change(&mut self) {
        let Some(snap) = &self.snap else { return };
        let p = &snap.prediction;
        let state = p.state;
        let before = std::mem::replace(&mut self.notified_state, state);
        if before.is_empty() || before == state || !snap.settings.notify {
            return;
        }
        let question = p.title.clone().unwrap_or_default();
        let (title, body) = match state {
            "open" => ("Prediction open", question),
            "won" | "lost" => {
                let first = state == "won";
                let winner = p.labels.as_ref().map(|l| l[usize::from(!first)].clone()).unwrap_or_default();
                ("Prediction paid out", if winner.is_empty() { question } else { format!("{question} {winner}") })
            }
            "refunded" => ("Prediction refunded", p.reason.clone().unwrap_or(question)),
            _ => return,
        };
        if self.notifier.is_none() {
            self.notifier = crate::tray::notifier(core_bot::app::APP_ID);
        }
        if let Some(n) = &self.notifier {
            crate::tray::notify(n, title, &body);
        }
    }

    /// After an update: the new version, a link to its release notes, and a
    /// close button. Shown on the first run of each new version.
    fn whats_new_banner(&mut self, ui: &mut Ui, look: &Look) {
        let Some(version) = self.whats_new.clone() else { return };
        let _words = theme::words_on(&[look.panel]);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
        let p = ui.painter().clone();
        let round = CornerRadius::same(20);
        p.rect_filled(r, round, look.panel);
        p.rect_stroke(r, round, egui::Stroke::new(2.0, look.pill_rim), egui::StrokeKind::Inside);
        crate::emoji::paint_text(ui, "🎉", pos2(r.left() + 30.0, r.center().y), 26.0, false);
        let close = Rect::from_center_size(pos2(r.right() - 28.0, r.center().y), Vec2::splat(32.0));
        if icon_button(ui, close, "whats-new-close", Icon::X, "Close").clicked() {
            self.whats_new = None;
        }
        let size = pill_size(ui, "What's new", false);
        let link = Rect::from_min_size(pos2(close.left() - 6.0 - size.x, r.center().y - size.y / 2.0), size);
        let resp = ui.interact(link, ui.scope_id().with("whats-new"), Sense::click());
        paint_pill(ui, link, &resp, "What's new", None, Kind::Quiet, true, 0.0);
        if resp.clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(format!("{RELEASES}/tag/v{version}")));
        }
        let clip = Rect::from_min_max(r.min, pos2(link.left() - 8.0, r.bottom()));
        theme::text(&p.with_clip_rect(clip), pos2(r.left() + 56.0, r.center().y), Align2::LEFT_CENTER, format!("Updated to {version}"), bold(M), TEXT);
        ui.add_space(12.0);
    }

    /// Across the top when Twitch can't run predictions: what's wrong and the
    /// button that fixes it.
    fn twitch_alert(&mut self, ui: &mut Ui, snap: &Snapshot, look: &Look) {
        let tw = &snap.twitch;
        let (title, sub, button) = if tw.expired {
            ("Twitch signed you out", "No predictions until you sign in.", "Reconnect")
        } else if !tw.connected {
            ("Twitch isn't connected", "No predictions until you connect.", "Connect")
        } else {
            // Connected: a quiet line saying which channel the bets go to.
            if !tw.login.is_empty() {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
                paint_icon(ui, Icon::Twitch, pos2(r.left() + 13.0, r.center().y), 16.0, theme::TWITCH);
                let p = ui.painter().with_clip_rect(r);
                let lead = theme::text(&p, pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, "Signed in as ", body(14.0), ink_dim());
                theme::text(&p, pos2(lead.right(), r.center().y), Align2::LEFT_CENTER, &tw.login, bold(14.0), ink_text());
                ui.add_space(10.0);
            }
            return;
        };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
        let p = ui.painter().clone();
        let round = CornerRadius::same(20);
        p.rect_filled(r, round, theme::lerp_color(look.panel, theme::TWITCH, 0.3));
        p.rect_stroke(r, round, egui::Stroke::new(2.0, theme::TWITCH), egui::StrokeKind::Inside);
        let c = pos2(r.left() + 34.0, r.center().y);
        p.circle_filled(c, 20.0, theme::TWITCH);
        paint_icon(ui, Icon::Twitch, c, 20.0, Color32::WHITE);
        let size = pill_size(ui, button, false);
        let left = r.left() + 66.0;
        let room = r.right() - 16.0 - size.x - 12.0 - left;
        let t = p.layout(title.to_owned(), bold(M), TEXT, room);
        let w = p.layout(sub.to_owned(), body(13.0), TEXT.gamma_multiply(0.78), room);
        let top = r.center().y - (t.size().y + 2.0 + w.size().y) / 2.0;
        let t_h = t.size().y;
        p.galley(pos2(left, top), t, TEXT);
        p.galley(pos2(left, top + t_h + 2.0), w, TEXT);
        if pill_in(ui, r.shrink2(vec2(16.0, 0.0)), "twitch-alert", button, Kind::Primary).clicked() {
            self.bridge.send(Action::StartTwitchLogin);
        }
        ui.add_space(16.0);
    }

    fn next_game(&mut self, ui: &mut Ui, snap: &Snapshot, look: &Look) {
        let emblem = match snap.settings.bet {
            Bet::Win => Slot::Win,
            Bet::Kills { .. } => Slot::Kills,
            Bet::Deaths { .. } => Slot::Deaths,
        };
        let paused = snap.settings.paused;
        let (panel, _) = ui.allocate_exact_size(vec2(ui.available_width(), 76.0), Sense::hover());
        let round = CornerRadius::same(24);
        let p = ui.painter().clone();
        p.rect_filled(panel, round, look.panel);

        // The bet: everything but the button.
        let button = Rect::from_center_size(pos2(panel.right() - 12.0 - 26.0, panel.center().y), Vec2::splat(52.0));
        let bet = Rect::from_min_max(panel.min, pos2(button.left() - 8.0, panel.bottom()));
        let resp = ui.interact(bet, ui.scope_id().with("next-game"), Sense::click());
        let label = if snap.skip_next {
            "Skipping".to_string()
        } else if snap.settings.surprise {
            "Surprise me".to_string()
        } else {
            bet_short(&snap.settings.bet)
        };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Next game: {label}")));
        if resp.hovered() {
            p.rect_filled(panel, round, wash(0.04));
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        p.rect_stroke(panel, round, egui::Stroke::new(2.0, look.pill_rim), egui::StrokeKind::Inside);
        let disc = pos2(panel.left() + 14.0 + 26.0, panel.center().y);
        p.circle_filled(disc, 26.0, look.pill);
        p.circle_stroke(disc, 25.0, egui::Stroke::new(2.0, look.pill_rim));
        if snap.settings.surprise && !snap.skip_next {
            crate::emoji::paint_text(ui, SURPRISE, disc, 28.0, false);
        } else {
            emblem.paint_at(ui, &snap.settings.icons, disc, 28.0, snap.skip_next);
        }
        let tx = disc.x + 26.0 + 14.0;
        theme::text(&p, pos2(tx, panel.center().y - 12.0), Align2::LEFT_CENTER, "NEXT GAME", bold(12.0), look.dim);
        let r = theme::text(&p, pos2(tx, panel.center().y + 10.0), Align2::LEFT_CENTER, &label, bold(20.0), TEXT);
        paint_icon(ui, Icon::ChevronRight, pos2(r.right() + 12.0, r.center().y + 1.0), 18.0, look.dim);
        if resp.clicked() {
            self.open_page(Page::Bet, snap);
        }

        // Pause, or Play while paused (lit, since nothing opens until it's pressed).
        let tip = if paused { "Resume predictions" } else { "Pause: no predictions until you resume" };
        let resp = ui.interact(button, ui.scope_id().with("pause"), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
        let hover = resp.hovered();
        let (fill, ink) = if paused { (if hover { theme::lerp_color(TEXT, DIM, 0.35) } else { TEXT }, ON_LIGHT) } else { (if hover { theme::lerp_color(look.pill, TEXT, 0.1) } else { look.pill }, TEXT) };
        p.circle_filled(button.center(), 26.0, fill);
        if !paused {
            p.circle_stroke(button.center(), 25.0, egui::Stroke::new(2.0, look.pill_rim));
            for dx in [-5.5, 5.5] {
                let bar = Rect::from_center_size(button.center() + vec2(dx, 0.0), vec2(6.0, 18.0));
                p.rect_filled(bar, CornerRadius::same(2), ink);
            }
        } else {
            let c = button.center() + vec2(2.0, 0.0);
            p.add(egui::Shape::convex_polygon(vec![c + vec2(-7.0, -10.0), c + vec2(10.0, 0.0), c + vec2(-7.0, 10.0)], ink, egui::Stroke::NONE));
        }
        if hover {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.on_hover_text(tip).clicked() {
            self.set_paused(snap, !paused);
        }
    }

    /// Refunds only after a deliberate 1.2 s hold, so a stray click can't.
    fn hold_to_refund(&mut self, ui: &mut Ui, look: &Look) {
        let t = ui.input(|i| i.time);
        let text = if self.hold_from.is_some() { "Keep holding" } else { "Hold to refund" };
        let w = ui.painter().layout_no_wrap(text.into(), bold(15.0), TEXT).size().x + 18.0 * 2.0 + 26.0;
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let rect = Rect::from_center_size(row.center(), vec2(w, 40.0));
        let resp = ui.interact(rect, ui.scope_id().with("refund"), Sense::click());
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
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Hold to refund"));
        let p = ui.painter();
        let round = CornerRadius::same(20);
        if resp.hovered() {
            p.rect_filled(rect, round, wash(0.05));
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if progress > 0.0 {
            let done = Rect::from_min_max(rect.min, pos2(rect.left() + rect.width() * progress, rect.bottom()));
            p.with_clip_rect(done.intersect(p.clip_rect())).rect_filled(rect, round, wash(0.16));
        }
        p.rect_stroke(rect, round, egui::Stroke::new(1.5, look.pill_rim), egui::StrokeKind::Inside);
        let ink = if resp.hovered() || progress > 0.0 { ink_text() } else { ink_dim() };
        crate::emoji::paint_text(ui, crate::emoji::REFUND, pos2(rect.left() + 18.0 + 9.0, rect.center().y), 18.0, false);
        theme::text(p, pos2(rect.left() + 18.0 + 26.0, rect.center().y), Align2::LEFT_CENTER, text, bold(15.0), ink);
    }
}

/// A past game: its result as an emblem, what it was, and the points.
fn history_row(ui: &mut Ui, g: &HistoryEntry, icons: &Icons) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    let stat = g.question.is_some();
    let (emblem, word) = match (g.result.as_str(), stat) {
        ("win", false) => (Some(Slot::Win), "Won"),
        ("loss", false) => (Some(Slot::Lose), "Lost"),
        ("win", true) => (Some(Slot::Yes), "Yes"),
        ("loss", true) => (Some(Slot::No), "No"),
        _ => (None, "Refunded"),
    };
    let time = when::clock(when::local(g.at));
    let parts = [g.question.as_ref().map(|_| g.queue.as_str()), g.note.as_deref(), Some(time.as_str())];
    let detail = parts.iter().flatten().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
    let what = g.question.as_deref().unwrap_or(&g.queue);
    theme::glass(ui.painter(), row, 0.8);
    let summary = format!("{word}. {what}. {detail}");
    ui.interact(row, ui.scope_id().with(("game", g.at)), Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &summary));
    let at = pos2(row.left() + 36.0, row.center().y);
    match emblem {
        Some(slot) => slot.paint_at(ui, icons, at, 32.0, false),
        None => crate::emoji::paint_text(ui, crate::emoji::REFUND, at, 32.0, false),
    }
    let p = ui.painter().clone();
    let mut right = row.right() - 20.0;
    if let Some(pts) = g.points.filter(|&n| n > 0) {
        let r = theme::text(&p, pos2(right, row.center().y), Align2::RIGHT_CENTER, board::compact(pts), theme::display(22.0), ink_text());
        Slot::Points.paint_at(ui, icons, pos2(r.left() - 16.0, row.center().y), 22.0, false);
        right = r.left() - 36.0;
    }
    let left = row.left() + 64.0;
    let clip = Rect::from_min_max(pos2(left, row.top()), pos2(right, row.bottom()));
    let p = p.with_clip_rect(clip.intersect(p.clip_rect()));
    theme::text(&p, pos2(left, row.center().y - 11.0), Align2::LEFT_CENTER, what, bold(M), ink_text());
    theme::text(&p, pos2(left, row.center().y + 11.0), Align2::LEFT_CENTER, detail, body(14.0), ink_dim());
}

/// Games further apart than this belong to different streams.
const SESSION_GAP_MS: u64 = 3 * 60 * 60 * 1000;

/// "TODAY · 6 GAMES · 4 WON · 2 LOST", from the newest game's day, with the
/// points chat put in at the right end.
fn session_header(ui: &mut Ui, games: &[&HistoryEntry], today: when::Local, icons: &Icons) {
    let Some(first) = games.first() else { return };
    // Kills and deaths predictions end Yes or No, not won or lost.
    let count = |r: &str, stat: bool| games.iter().filter(|g| g.result == r && g.question.is_some() == stat).count();
    let points: u64 = games.iter().filter_map(|g| g.points).sum();
    let mut parts = vec![when::day_label(when::local(first.at), today)];
    parts.push(if games.len() == 1 { "1 game".into() } else { format!("{} games", games.len()) });
    let refunds = games.iter().filter(|g| g.result == "refund").count();
    let tally = [(count("win", false), "won"), (count("loss", false), "lost"), (count("win", true), "yes"), (count("loss", true), "no"), (refunds, "refunded")];
    for (n, word) in tally {
        if n > 0 {
            parts.push(format!("{n} {word}"));
        }
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
    let mut right = r.right() - 6.0;
    if points > 0 {
        let p = ui.painter();
        let n = theme::text(p, pos2(right, r.center().y), Align2::RIGHT_CENTER, board::compact(points), bold(12.0), ink_dim());
        Slot::Points.paint_at(ui, icons, pos2(n.left() - 10.0, r.center().y), 14.0, false);
        right = n.left() - 24.0;
    }
    let clip = Rect::from_min_max(r.min, pos2(right, r.bottom())).intersect(ui.clip_rect());
    let text = parts.join(" · ").to_uppercase();
    theme::text(&ui.painter().with_clip_rect(clip), pos2(r.left() + 6.0, r.center().y), Align2::LEFT_CENTER, text, bold(12.0), ink_dim());
}

// ---------------------------------------------------------------- pages ---

const WINDOWS: [(u32, &str); 5] = [(60, "1m"), (120, "2m"), (180, "3m"), (300, "5m"), (600, "10m")];

impl App {
    fn settings_page(&mut self, ui: &mut Ui, snap: &Snapshot, look: &Look) {
        match self.section {
            None => self.settings_list(ui, snap, look),
            Some(Section::Colors) => self.colors_section(ui, look),
            Some(Section::Icons) => self.icons_section(ui, look),
            Some(Section::Prediction) => self.prediction_section(ui),
            Some(Section::Games) => self.games_section(ui),
            Some(Section::Pc) => self.pc_section(ui),
            Some(Section::Twitch) => self.twitch_section(ui, snap),
            Some(Section::Data) => self.data_section(ui, snap),
            Some(Section::About) => self.about_section(ui),
        }
    }

    /// Settings' first page: a link to each page, with what it's set to now.
    fn settings_list(&mut self, ui: &mut Ui, snap: &Snapshot, look: &Look) {
        let d = &self.draft;
        let palette = match d.colors.palette {
            Palette::Neutral => "Neutral",
            Palette::Pastel => "Pastel",
            Palette::Bubblegum => "Bubblegum",
            Palette::Monochrome => "Monochrome",
            Palette::Redline => "Redline",
            Palette::Navy => "Navy",
            Palette::Custom => "Custom",
        };
        let mut icons = d.icons.clone();
        let picked = icons.all_mut().iter().filter(|s| !s.is_empty()).count();
        let icons_now = match picked {
            0 => "Default".to_string(),
            1 => "1 changed".to_string(),
            n => format!("{n} changed"),
        };
        let window = WINDOWS.iter().find(|(s, _)| *s == d.window_secs).map_or_else(|| format!("{}s", d.window_secs), |(_, l)| (*l).to_string());
        let [a, b] = &d.labels;
        let q = &d.queues;
        let on: Vec<&str> = [(q.solo_duo, "Solo/Duo"), (q.flex, "Flex"), (q.normals, "Normals"), (q.aram, "ARAM"), (q.customs, "Customs")]
            .into_iter()
            .filter_map(|(v, name)| v.then_some(name))
            .collect();
        let games = if on.is_empty() { "None, so no predictions".to_string() } else { on.join(", ") };
        let starts = match *self.autostart.lock().expect("autostart slot") {
            Some(st) if st.start().is_some() => "Starts with Windows",
            _ => "Doesn't start with Windows",
        };
        let pc = format!("{starts} · updates {}", if d.auto_update { "on" } else { "off" });
        let twitch = if snap.twitch.connected { format!("Signed in as {}", snap.twitch.login) } else { "Not connected".to_string() };
        let stream = [
            (Section::Colors, palette.to_string()),
            (Section::Icons, icons_now),
            (Section::Prediction, format!("{a} or {b} · {window} to predict")),
            (Section::Games, games),
        ];
        let app = [
            (Section::Pc, pc),
            (Section::Twitch, twitch),
            (Section::Data, "Remove everything from this PC".to_string()),
            (Section::About, format!("Version {}", env!("CARGO_PKG_VERSION"))),
        ];
        eyebrow(ui, "STREAM");
        ui.add_space(8.0);
        let mut go = link_group(ui, "stream", &stream, look);
        ui.add_space(24.0);
        eyebrow(ui, "APP");
        ui.add_space(8.0);
        go = go.or(link_group(ui, "app", &app, look));
        if go.is_some() {
            self.section = go;
        }
        ui.add_space(24.0);
        support_card(ui, look);
    }

    fn prediction_section(&mut self, ui: &mut Ui) {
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
        para(ui, "What chat sees on Win or lose predictions.", ink_faint());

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
        para(ui, "Kills and deaths predictions always use Yes and No.", ink_faint());

        ui.add_space(24.0);
        label_strong(ui, "Time to predict");
        ui.add_space(8.0);
        let sel = WINDOWS.iter().position(|(s, _)| *s == self.draft.window_secs);
        let labels: Vec<&str> = WINDOWS.iter().map(|(_, l)| *l).collect();
        if let Some(i) = segments(ui, "window", &labels, sel) {
            self.draft.window_secs = WINDOWS[i].0;
            self.save();
        }
    }

    fn games_section(&mut self, ui: &mut Ui) {
        para(ui, "A prediction opens when one of these starts.", ink_dim());
        ui.add_space(16.0);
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
    }

    fn pc_section(&mut self, ui: &mut Ui) {
        let state = *self.autostart.lock().expect("autostart slot");
        match state {
            Some(fastframe_autostart::State::Unsupported) => para(ui, "Start with Windows isn't available for this copy.", ink_faint()),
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
                para(ui, "Opens minimized when you sign in, so it's never forgotten.", ink_faint());
            }
            None => para(ui, "Checking Start with Windows", ink_faint()),
        }
        ui.add_space(8.0);
        let mut auto = self.draft.auto_update;
        if toggle_row(ui, "Get updates automatically", &mut auto) {
            self.draft.auto_update = auto;
            self.save();
        }
        para(ui, "Downloads new versions in the background. They install only when you restart.", ink_faint());
        ui.add_space(8.0);
        let mut notify = self.draft.notify;
        if toggle_row(ui, "Notify me", &mut notify) {
            self.draft.notify = notify;
            self.save();
        }
        para(ui, "A Windows notification when a prediction opens and when it ends. Leave it off if you capture your whole desktop on stream.", ink_faint());
        ui.add_space(8.0);
        para(ui, "Closing the window keeps the app running in the notification area (bottom right, by the clock), so predictions keep going. Right-click its crystal ball to quit.", ink_faint());
    }

    fn twitch_section(&mut self, ui: &mut Ui, snap: &Snapshot) {
        if snap.twitch.connected {
            para(ui, &format!("Signed in as {}", snap.twitch.login), ink_dim());
            ui.add_space(16.0);
            let text = if self.disconnect_armed { "Click again to disconnect" } else { "Disconnect Twitch" };
            let resp = pill(ui, text, None, Kind::Quiet, true, true);
            if resp.clicked() {
                if self.disconnect_armed {
                    self.bridge.send(Action::DisconnectTwitch);
                    self.page = Page::Home;
                    self.section = None;
                }
                self.disconnect_armed = !self.disconnect_armed;
            }
        } else {
            para(ui, "Not connected", ink_dim());
        }
    }

    fn data_section(&mut self, ui: &mut Ui, snap: &Snapshot) {
        // Chat's points are on the line while a prediction is open.
        let live = status(snap).live;
        let note = if live {
            "Refund or finish this prediction first."
        } else {
            "Signs out of Twitch, turns off Start with Windows and deletes your settings and history from this PC. Then the app closes."
        };
        para(ui, note, ink_faint());
        ui.add_space(16.0);
        let text = if self.remove_armed { "Click again to remove everything" } else { "Remove all my data" };
        if pill(ui, text, None, Kind::Quiet, !live, true).clicked() {
            if self.remove_armed {
                self.bridge.send(Action::RemoveAllData);
            }
            self.remove_armed = !self.remove_armed;
        }
    }

    fn about_section(&mut self, ui: &mut Ui) {
        para(ui, &format!("Version {}", env!("CARGO_PKG_VERSION")), ink_dim());
        ui.add_space(16.0);
        para(ui, "Found a bug? Copy the details, then send them with what happened.", ink_faint());
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            if pill(ui, "Report a bug", Some((Mark::Icon(Icon::ChevronRight), true)), Kind::Quiet, true, false).clicked() {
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
        para(ui, RIOT_DISCLAIMER, ink_faint());
    }

    /// A small sample card in the colours and icons being picked, so a
    /// change shows before it's on stream.
    fn preview(&mut self, ui: &mut Ui, look: &Look) {
        let b = self.demo.board();
        let rect = card_rect(ui, 0.5, &b);
        let icons = self.draft.icons.clone();
        self.sample.show(ui, rect, &b, look, &icons);
        ui.add_space(16.0);
    }

    /// Colors: the sample card, the ready-made palettes as small cards, then
    /// Custom with its own small card beside a picker for the card and each side.
    fn colors_section(&mut self, ui: &mut Ui, look: &Look) {
        self.preview(ui, look);

        // The ready-made palettes: small cards, three to a row, each in its
        // own card colour with its two sides as a tiny dial.
        const PALETTES: [(Palette, &str); 6] = [
            (Palette::Neutral, "Neutral"),
            (Palette::Pastel, "Pastel"),
            (Palette::Bubblegum, "Bubblegum"),
            (Palette::Monochrome, "Monochrome"),
            (Palette::Redline, "Redline"),
            (Palette::Navy, "Navy"),
        ];
        let gap = 8.0;
        let w = (ui.available_width() - 2.0 * gap) / 3.0;
        for row in PALETTES.chunks(3) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &(palette, name) in row {
                    let each = Look::of(&core_bot::store::Colors { palette, ..self.draft.colors });
                    let on = self.draft.colors.palette == palette;
                    let (cell, resp) = ui.allocate_exact_size(vec2(w, 92.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
                    let p = ui.painter();
                    let round = CornerRadius::same(18);
                    let fill = each.card[0];
                    p.rect_filled(cell, round, if resp.hovered() && !on { theme::lerp_color(fill, TEXT, 0.06) } else { fill });
                    p.rect_stroke(cell, round, egui::Stroke::new(if on { 3.0 } else { 2.0 }, if on { ink_text() } else { look.pill_rim }), egui::StrokeKind::Inside);
                    half_dial(p, pos2(cell.center().x, cell.top() + 46.0), 24.0, [each.sides[0].fill, each.sides[1].fill]);
                    theme::text(p, pos2(cell.center().x, cell.top() + 70.0), Align2::CENTER_CENTER, name, bold(15.0), each.text);
                    if resp.hovered() && !on {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() && !on {
                        self.draft.colors.palette = palette;
                        self.save();
                    }
                }
            });
            ui.add_space(gap);
        }

        // Custom, on its own: a small card in its colours beside the three
        // pickers, so a change shows right where it's made.
        ui.add_space(12.0);
        eyebrow(ui, "CUSTOM");
        let custom = Look::of(&core_bot::store::Colors { palette: Palette::Custom, ..self.draft.colors });
        let on = self.draft.colors.palette == Palette::Custom;
        let b = self.demo.board();
        let pw = 132.0;
        let ph = pw / board::aspect(&b);
        let rows = 3.0 * 52.0 + 2.0 * gap;
        let pad = 12.0;
        let (block, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ph.max(rows) + 2.0 * pad), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, "Custom"));
        let round = CornerRadius::same(20);
        ui.painter().rect_filled(block, round, look.panel);
        ui.painter().rect_stroke(block, round, egui::Stroke::new(if on { 3.0 } else { 2.0 }, if on { ink_text() } else { look.pill_rim }), egui::StrokeKind::Inside);
        if resp.hovered() && !on {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() && !on {
            self.draft.colors.palette = Palette::Custom;
            self.save();
        }
        let card = Rect::from_min_size(pos2(block.left() + pad, block.center().y - ph / 2.0), vec2(pw, ph));
        let icons = self.draft.icons.clone();
        self.custom_sample.show(ui, card, &b, &custom, &icons);

        // Card, first side, second side: each a row with what it colours, then the picker.
        let left = card.right() + pad;
        let top = block.center().y - rows / 2.0;
        let mut changed = false;
        for k in 0..3 {
            let cell = Rect::from_min_size(pos2(left, top + k as f32 * (52.0 + gap)), vec2(block.right() - pad - left, 52.0));
            ui.painter().rect_filled(cell, CornerRadius::same(16), look.pill);
            let mark = pos2(cell.left() + 26.0, cell.center().y);
            if k == 0 {
                let mini = Rect::from_center_size(mark, vec2(20.0, 26.0));
                ui.painter().rect_filled(mini, CornerRadius::same(5), custom.card[0]);
                ui.painter().rect_stroke(mini, CornerRadius::same(5), egui::Stroke::new(2.0, look.pill_rim), egui::StrokeKind::Inside);
            } else {
                let emblem = if k == 1 { Slot::Win } else { Slot::Lose };
                emblem.paint_at(ui, &self.draft.icons, mark, 24.0, false);
            }
            let pick = Rect::from_min_size(pos2(cell.left() + 50.0, cell.center().y - 14.0), vec2(cell.width() - 62.0, 28.0));
            // An outline, so a colour close to the row's own still shows as a button.
            ui.painter().rect_stroke(pick.expand(2.0), CornerRadius::same(16), egui::Stroke::new(2.0, wash(0.35)), egui::StrokeKind::Inside);
            let mut inner = ui.new_child(UiBuilder::new().max_rect(pick));
            inner.spacing_mut().interact_size = pick.size();
            let (value, hint) = match k {
                0 => (&mut self.draft.colors.card, "The card's colour. Very light colours are darkened so the words stay readable."),
                1 => (&mut self.draft.colors.custom[0], "The first side's colour"),
                _ => (&mut self.draft.colors.custom[1], "The second side's colour"),
            };
            changed |= egui::color_picker::color_edit_button_srgb(&mut inner, value).on_hover_text(hint).changed();
        }
        if changed {
            // Picking a colour here means using Custom.
            self.draft.colors.palette = Palette::Custom;
            self.colors_changed = Some(ui.input(|i| i.time));
        }
        ui.add_space(12.0);
        // Saved a moment after the last change, so a drag isn't a save a frame.
        if let Some(at) = self.colors_changed {
            let t = ui.input(|i| i.time);
            if t - at >= 0.3 {
                self.colors_changed = None;
                self.save();
            } else {
                ui.ctx().request_repaint_after(Duration::from_secs_f64(0.3 - (t - at)));
            }
        }
        // The card's font: small tiles, three to a row, each showing a
        // number in its own font with its name under it.
        ui.add_space(12.0);
        eyebrow(ui, "FONT");
        const FONTS: [(theme::Font, &str); 6] = [
            (theme::Font::Classic, "Classic"),
            (theme::Font::Bubbly, "Bubbly"),
            (theme::Font::Chunky, "Chunky"),
            (theme::Font::Arcade, "Arcade"),
            (theme::Font::Wide, "Wide"),
            (theme::Font::Esports, "Esports"),
        ];
        let w = (ui.available_width() - 2.0 * gap) / 3.0;
        for row in FONTS.chunks(3) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &(font, name) in row {
                    let on = self.draft.colors.font == font;
                    let (cell, resp) = ui.allocate_exact_size(vec2(w, 84.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
                    let p = ui.painter();
                    let round = CornerRadius::same(18);
                    let fill = look.card[0];
                    p.rect_filled(cell, round, if resp.hovered() && !on { theme::lerp_color(fill, TEXT, 0.06) } else { fill });
                    p.rect_stroke(cell, round, egui::Stroke::new(if on { 3.0 } else { 2.0 }, if on { ink_text() } else { look.pill_rim }), egui::StrokeKind::Inside);
                    // At most 28 px, smaller where a wide font needs it to fit inside the tile.
                    let wide = p.layout_no_wrap("29,650".into(), theme::card_font(font, 28.0), look.text).size().x;
                    let size = 28.0 * ((cell.width() - 28.0) / wide).min(1.0);
                    theme::text(p, pos2(cell.center().x, cell.top() + 34.0), Align2::CENTER_CENTER, "29,650", theme::card_font(font, size), look.text);
                    theme::text(p, pos2(cell.center().x, cell.top() + 64.0), Align2::CENTER_CENTER, name, bold(14.0), look.dim);
                    if resp.hovered() && !on {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() && !on {
                        self.draft.colors.font = font;
                        self.save();
                    }
                }
            });
            ui.add_space(gap);
        }
        ui.add_space(4.0);
        para(ui, "Saved as you pick. The app and the stream overlay both use these.", ink_faint());
    }

    /// Icons: each changeable one in a box. Click a box and press Win + . for
    /// the Windows emoji panel; an empty box shows (and keeps) the default.
    fn icons_section(&mut self, ui: &mut Ui, look: &Look) {
        self.preview(ui, look);
        let cols = 4;
        let gap = 8.0;
        let w = (ui.available_width() - gap * (cols - 1) as f32) / cols as f32;
        let mut changed = false;
        for row in Slot::ALL.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &slot in row {
                    let (cell, _) = ui.allocate_exact_size(vec2(w, 92.0), Sense::hover());
                    let i = Slot::ALL.iter().position(|s| *s == slot).unwrap_or(0);
                    let p = ui.painter().clone();
                    let round = CornerRadius::same(18);
                    p.rect_filled(cell, round, look.panel);
                    p.rect_stroke(cell, round, egui::Stroke::new(2.0, look.pill_rim), egui::StrokeKind::Inside);
                    theme::text(&p, pos2(cell.center().x, cell.bottom() - 16.0), Align2::CENTER_CENTER, slot.name(), bold(13.0), look.dim);
                    // The box: a text field big enough for one emoji.
                    let field = Rect::from_center_size(pos2(cell.center().x, cell.top() + 36.0), vec2(w - 16.0, 52.0));
                    let mut inner = ui.new_child(UiBuilder::new().max_rect(field));
                    let edit = &mut self.icon_edit[i];
                    let r = inner.add(
                        egui::TextEdit::singleline(edit)
                            .char_limit(ICON_MAX)
                            .font(theme::emoji(30.0))
                            .align(Align2::CENTER_CENTER)
                            .desired_width(field.width())
                            .min_size(field.size())
                            .frame(egui::Frame::NONE)
                            .margin(egui::Margin::ZERO),
                    );
                    let r = r.on_hover_text(format!("{}: click, then press Win + . to pick an emoji. Empty uses the default.", slot.name()));
                    if edit.trim().is_empty() && !r.has_focus() {
                        slot.paint_default(ui, field.center(), 36.0, false);
                    }
                    if r.has_focus() {
                        p.rect_stroke(cell, round, egui::Stroke::new(2.0, TEXT), egui::StrokeKind::Inside);
                    }
                    if r.changed() {
                        changed = true;
                    }
                }
            });
            ui.add_space(gap);
        }
        if changed {
            let mut icons = self.draft.icons.clone();
            for (slot, text) in icons.all_mut().into_iter().zip(self.icon_edit.iter()) {
                *slot = text.trim().chars().take(ICON_MAX).collect();
            }
            if icons != self.draft.icons {
                self.draft.icons = icons;
                self.save();
            }
        }
        para(ui, "Click a box, then press Win + . to pick any emoji. Clear a box to get its default back. Saved as you pick.", ink_faint());
    }

    fn bet_page(&mut self, ui: &mut Ui, snap: &Snapshot) {
        para(ui, "What chat predicts when your next game starts.", ink_dim());
        ui.add_space(24.0);
        let sel = match (self.draft.surprise, self.draft.bet) {
            (true, _) => 3,
            (_, Bet::Win) => 0,
            (_, Bet::Kills { .. }) => 1,
            (_, Bet::Deaths { .. }) => 2,
        };
        if let Some(i) = segments(ui, "kind", &["Win", "Kills", "Deaths", "Surprise"], Some(sel))
            && i != sel {
                self.draft.surprise = i == 3;
                self.draft.bet = match i {
                    0 => Bet::Win,
                    1 => Bet::Kills { n: self.last_n.0 },
                    2 => Bet::Deaths { n: self.last_n.1 },
                    _ => self.draft.bet,
                };
                self.save();
            }

        if self.draft.surprise {
            ui.add_space(32.0);
            rule_here(ui);
            ui.add_space(24.0);
            para(ui, "Each game, your chat sees one of", ink_faint());
            ui.add_space(8.0);
            for roll in 0..3 {
                let bet = self.draft.bet.surprise(roll);
                let [a, b] = self.draft.choices_for(bet);
                label_strong(ui, &bet.title(&self.draft.title));
                para(ui, &format!("{a} or {b}"), ink_dim());
                ui.add_space(10.0);
            }
            self.skip_row(ui, snap);
            return;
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
        para(ui, "Your chat sees", ink_faint());
        ui.add_space(8.0);
        label_strong(ui, &self.draft.bet.title(&self.draft.title));
        ui.add_space(4.0);
        let [a, b] = self.draft.choices();
        para(ui, &format!("{a} or {b}"), ink_dim());
        ui.add_space(24.0);
        para(
            ui,
            "Starts with your next game. Kills and deaths come from the end-of-game screen; if they can't be read, everyone gets their points back.",
            ink_faint(),
        );
        self.skip_row(ui, snap);
    }

    /// Skip this game: one game with no prediction, then back to normal.
    fn skip_row(&mut self, ui: &mut Ui, snap: &Snapshot) {
        ui.add_space(32.0);
        rule_here(ui);
        ui.add_space(24.0);
        let (text, note) = if snap.skip_next {
            ("Don't skip", "Your next game gets no prediction. After it, predictions come back by themselves.")
        } else {
            ("Skip just the next game", "No prediction for one game, then back to normal. Pause stops them until you resume.")
        };
        para(ui, note, ink_faint());
        ui.add_space(12.0);
        if pill(ui, text, None, Kind::Quiet, true, true).clicked() {
            self.bridge.send(Action::SkipNextGame(!snap.skip_next));
        }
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
    fn overlay_window(&mut self, ctx: &egui::Context, snap: &Snapshot, look: &Look) {
        if !self.overlay {
            self.overlay_sample = false;
            return;
        }
        let real = overlay_board_of(snap);
        if real.as_ref().is_some_and(|b| b.phase != Phase::Idle) {
            self.overlay_sample = false;
        }
        let b = if self.overlay_sample {
            let t = ctx.input(|i| i.time);
            ctx.request_repaint_after(self.demo.advance(t));
            Some(self.demo.board())
        } else {
            real
        };
        let icons = self.icons(snap);
        let (board, chroma, open) = (&mut self.overlay_board, &mut self.chroma, &mut self.overlay);
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("prediction-overlay"),
            egui::ViewportBuilder::default()
                .with_title("Prediction overlay")
                .with_icon(crate::tray::window_icon())
                // See-through around the card, for OBS's Game Capture with
                // Allow Transparency.
                .with_transparent(true)
                .with_inner_size([388.0, 506.0])
                .with_min_inner_size([194.0, 253.0]),
            |ui, _class| {
                if ui.input(|i| i.viewport().close_requested()) {
                    *open = false;
                }
                if ui.input(|i| i.key_pressed(Key::G)) {
                    *chroma = !*chroma;
                }
                if b.as_ref().is_some_and(|b| matches!(b.phase, Phase::Open { .. })) {
                    ui.ctx().request_repaint_after(Duration::from_secs(1));
                }
                let fill = if *chroma { Color32::from_rgb(0, 255, 0) } else { Color32::TRANSPARENT };
                egui::CentralPanel::default().frame(egui::Frame::NONE.fill(fill)).show(ui, |ui| {
                    // Nothing for chat to bet on: nothing on stream.
                    if let Some(b) = &b {
                        let rect = ui.max_rect();
                        board.show(ui, rect, b, look, &icons);
                    }
                });
            },
        );
    }
}

// ------------------------------------------------------------- the demo ---

/// The setup screen's sample bet: a random walk, a step every 2 s, with a
/// timer that counts down one second per second like a live one.
struct Demo {
    share: f32,
    first: Side,
    second: Side,
    secs_left: u64,
    seed: u64,
    last: f64,
    ticks: u64,
}

impl Demo {
    fn new() -> Self {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0x9e37_79b9, |d| d.as_nanos() as u64) | 1;
        let mut d = Self {
            share: 56.0,
            first: Side { label: "Win".into(), users: 12, points: 11_800 },
            second: Side { label: "Lose".into(), users: 9, points: 8_200 },
            secs_left: 96,
            seed,
            last: f64::NEG_INFINITY,
            ticks: 0,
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
        let total = self.first.points + self.second.points + (200.0 + self.random() * 800.0).round() as u64;
        self.first.points = (total as f32 * self.share / 100.0).round() as u64;
        self.second.points = total - self.first.points;
        self.first.users += u64::from(self.random() < 0.5);
        self.second.users += u64::from(self.random() < 0.4);
    }

    /// Moves the sample on by whole seconds of time `t`: the timer drops one
    /// a second and the bet steps every other second. Returns when to wake.
    fn advance(&mut self, t: f64) -> Duration {
        if t - self.last >= 1.0 {
            self.secs_left = if self.secs_left <= 1 { 120 } else { self.secs_left - 1 };
            self.ticks += 1;
            if self.ticks.is_multiple_of(2) {
                self.step();
            }
            self.last = t;
        }
        Duration::from_secs_f64((1.0 - (t - self.last)).max(0.05))
    }

    fn board(&self) -> Board {
        Board {
            title: Some("Will I win?".into()),
            kind: board::Kind::Win,
            n: None,
            phase: Phase::Open { secs_left: self.secs_left },
            sides: Some([self.first.clone(), self.second.clone()]),
            stat: None,
            word: String::new(),
            note: None,
            waiting: false,
        }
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

/// The words' colours for whatever they sit on now (see `theme::words_on`).
fn ink_text() -> Color32 {
    theme::words().text
}
fn ink_dim() -> Color32 {
    theme::words().dim
}
fn ink_faint() -> Color32 {
    theme::words().faint
}

fn heading(ui: &mut Ui, s: &str) {
    ui.add(egui::Label::new(RichText::new(s).font(bold(L)).color(ink_text())).wrap());
}
fn label_strong(ui: &mut Ui, s: &str) {
    ui.add(egui::Label::new(RichText::new(s).font(bold(M)).color(ink_text())).wrap());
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

/// The scoreboard's place for `b`: `scale` of the full width, at the card's
/// shape for that state.
fn card_rect(ui: &mut Ui, scale: f32, b: &Board) -> Rect {
    let w = ui.available_width() * scale;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), w / board::aspect(b)), Sense::hover());
    Rect::from_center_size(row.center(), vec2(w, row.height()))
}

/// Two colours as a half disc, first on the left: a palette's tiny dial.
fn half_dial(p: &egui::Painter, c: egui::Pos2, r: f32, colors: [Color32; 2]) {
    use std::f32::consts::{FRAC_PI_2, PI};
    for (k, (a0, a1)) in [(PI, FRAC_PI_2), (FRAC_PI_2, 0.0)].into_iter().enumerate() {
        let mut pts = vec![c];
        for i in 0..=12 {
            let a = a0 + (a1 - a0) * i as f32 / 12.0;
            pts.push(pos2(c.x + r * a.cos(), c.y - r * a.sin()));
        }
        p.add(egui::Shape::convex_polygon(pts, colors[k], egui::Stroke::NONE));
    }
}

/// A Lucide outline or a Twemoji picture.
#[derive(Clone, Copy)]
enum Mark {
    Icon(Icon),
    Emoji(Emoji),
}

impl Mark {
    fn paint(self, ui: &Ui, center: egui::Pos2, tint: Color32) {
        match self {
            Mark::Icon(i) => paint_icon(ui, i, center, 20.0, tint),
            Mark::Emoji(e) => e.paint_at(ui, center, 24.0, false),
        }
    }
}

/// A header button: a soft pill with a word, an emoji, or a light then a word.
fn header_pill(ui: &mut Ui, rect: Rect, id: &str, text: Option<&str>, emoji: Option<Emoji>, light: Option<Color32>, tip: &str) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    let p = ui.painter();
    let round = CornerRadius::same((rect.height() / 2.0) as u8);
    p.rect_filled(rect, round, wash(if resp.hovered() { 0.14 } else { 0.08 }));
    p.rect_stroke(rect, round, egui::Stroke::new(1.5, wash(0.12)), egui::StrokeKind::Inside);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if let Some(e) = emoji {
        e.paint_at(ui, rect.center(), 18.0, false);
    }
    if let Some(t) = text {
        let mut x = rect.left() + 14.0;
        if let Some(c) = light {
            p.circle_filled(pos2(x + 4.0, rect.center().y), 4.0, c);
            x += 15.0;
        }
        theme::text(p, pos2(x, rect.center().y), Align2::LEFT_CENTER, t, bold(15.0), ink_text());
    }
    resp.on_hover_text(tip)
}

/// A rounded panel of links, one row per Settings page: its emoji, its name,
/// what it's set to now, and a chevron. Returns the one clicked.
fn link_group(ui: &mut Ui, id: &str, rows: &[(Section, String)], look: &Look) -> Option<Section> {
    const ROW: f32 = 64.0;
    const ROUND: u8 = 20;
    let (group, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW * rows.len() as f32), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(group, CornerRadius::same(ROUND), look.panel);
    let last = rows.len().saturating_sub(1);
    let mut picked = None;
    for (i, (section, now)) in rows.iter().enumerate() {
        let row = Rect::from_min_size(pos2(group.left(), group.top() + ROW * i as f32), vec2(group.width(), ROW));
        let resp = ui.interact(row, ui.scope_id().with((id, i)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, section.title()));
        if resp.hovered() {
            let top = if i == 0 { ROUND } else { 0 };
            let bottom = if i == last { ROUND } else { 0 };
            let corners = CornerRadius { nw: top, ne: top, sw: bottom, se: bottom };
            p.rect_filled(row, corners, theme::lerp_color(look.panel, TEXT, 0.05));
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if i > 0 {
            p.hline(row.left() + 64.0..=row.right() - 16.0, row.top(), egui::Stroke::new(1.0, look.pill_rim));
        }
        crate::emoji::paint_text(ui, section.emoji(), pos2(row.left() + 34.0, row.center().y), 28.0, false);
        theme::text(&p, pos2(row.left() + 64.0, row.center().y - 10.0), Align2::LEFT_CENTER, section.title(), bold(M), TEXT);
        theme::text(&p, pos2(row.left() + 64.0, row.center().y + 11.0), Align2::LEFT_CENTER, now, body(13.0), look.dim);
        paint_icon(ui, Icon::ChevronRight, pos2(row.right() - 24.0, row.center().y), 18.0, look.dim);
        if resp.clicked() {
            picked = Some(*section);
        }
    }
    p.rect_stroke(group, CornerRadius::same(ROUND), egui::Stroke::new(2.0, look.pill_rim), egui::StrokeKind::Inside);
    picked
}

const KO_FI: &str = "https://ko-fi.com/mythicgodx";

/// The maker's note under the Settings list: a wave, a thank-you, and the
/// Ko-fi and X links.
fn support_card(ui: &mut Ui, look: &Look) {
    let _words = theme::words_on(&[look.panel]);
    egui::Frame::NONE
        .fill(look.panel)
        .stroke(egui::Stroke::new(2.0, look.pill_rim))
        .corner_radius(CornerRadius::same(20))
        .inner_margin(egui::Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
            crate::emoji::paint_text(ui, "👋", pos2(r.left() + 14.0, r.center().y), 28.0, false);
            theme::text(ui.painter(), pos2(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, "Thanks for using Mythic Guess!", bold(M), TEXT);
            ui.add_space(8.0);
            para(ui, "If you feel like supporting me, here's my Ko-fi. You can also follow me on X.", look.dim);
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if pill(ui, "Ko-fi", Some((Mark::Icon(Icon::ExternalLink), true)), Kind::Primary, true, false).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(KO_FI));
                }
                if pill(ui, "@MythicGodX", Some((Mark::Icon(Icon::ExternalLink), true)), Kind::Quiet, true, false).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(BUG_REPORTS));
                }
            });
        });
}

/// A small capitals label over a group.
fn eyebrow(ui: &mut Ui, s: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    theme::text(&p, pos2(r.left() + 6.0, r.center().y), Align2::LEFT_CENTER, s, bold(12.0), ink_dim());
}

fn icon_button(ui: &mut Ui, rect: Rect, id: &str, icon: Icon, tip: &str) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(10), wash(0.08));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    paint_icon(ui, icon, rect.center(), 20.0, if resp.hovered() { ink_text() } else { ink_dim() });
    resp.on_hover_text(tip)
}

/// An icon, before the label or (`true`) after it.
type PillIcon = Option<(Mark, bool)>;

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
        (_, false) => (wash(0.06), ink_faint()),
        (Kind::Primary, true) => (if down { DIM } else if hover { theme::lerp_color(TEXT, DIM, 0.35) } else { TEXT }, ON_LIGHT),
        (Kind::Quiet, true) => (wash(if down { 0.16 } else if hover { 0.12 } else { 0.08 }), ink_text()),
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
    let top = theme::cap_top(p, &bold(M), y);
    match icon {
        Some((i, false)) => {
            i.paint(ui, pos2(x0 + 10.0, y), ink);
            p.galley(pos2(x0 + iw, top), galley, ink);
        }
        Some((i, true)) => {
            let w = galley.size().x;
            p.galley(pos2(x0, top), galley, ink);
            i.paint(ui, pos2(x0 + w + 18.0, y), ink);
        }
        None => p.galley(pos2(x0, top), galley, ink),
    }
    if hover {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

/// A setup step: icon, title and a line under it. Returns the row, for what
/// goes at its right end.
fn step_row(ui: &mut Ui, icon: Mark, title: &str, sub: &str) -> Rect {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 80.0), Sense::hover());
    let y = row.center().y;
    icon.paint(ui, pos2(row.left() + 10.0, y - 12.0), ink_text());
    let p = ui.painter();
    theme::text(p, pos2(row.left() + 36.0, y - 12.0), Align2::LEFT_CENTER, title, bold(M), ink_text());
    theme::text(p, pos2(row.left() + 36.0, y + 12.0), Align2::LEFT_CENTER, sub, body(M), ink_dim());
    row
}

fn done_mark(ui: &Ui, row: Rect, text: &str, on: bool) {
    let color = if on { ink_text() } else { ink_faint() };
    let r = theme::text(ui.painter(), pos2(row.right(), row.center().y - 12.0), Align2::RIGHT_CENTER, text, body(M), color);
    if on {
        paint_icon(ui, Icon::Check, pos2(r.left() - 14.0, r.center().y), 16.0, ink_text());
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
        theme::text(ui.painter(), cell.center(), Align2::CENTER_CENTER, *label, if on { bold(M) } else { body(M) }, if on { ON_LIGHT } else { ink_dim() });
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
    theme::text(p, row.left_center(), Align2::LEFT_CENTER, label, body(M), ink_text());
    let track = Rect::from_min_size(pos2(row.right() - 44.0, row.center().y - 13.0), vec2(44.0, 26.0));
    p.rect_filled(track, CornerRadius::same(13), theme::lerp_color(wash(0.16), TEXT, t));
    let knob_x = egui::lerp(track.left() + 13.0..=track.right() - 13.0, t);
    p.circle_filled(pos2(knob_x, track.center().y), 9.0, theme::lerp_color(ink_dim(), ON_LIGHT, t));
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
        paint_icon(ui, icon, b.center(), 20.0, if enabled { ink_text() } else { ink_faint() });
        if enabled && resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() && enabled {
            next = Some(v);
        }
        let _ = resp.on_hover_text(tip);
    }
    theme::text(ui.painter(), row.center(), Align2::CENTER_CENTER, format!("{n}"), bold(XL), ink_text());
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    theme::text(ui.painter(), r.center(), Align2::CENTER_CENTER, unit, body(M), ink_faint());
    next
}
