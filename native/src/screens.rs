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
use core_bot::store::{AppSettings, Bet, Colors, Icons, Palette, StyleLook, BET_N_MAX, BET_N_MIN, ICON_MAX};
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
    Overlay,
    Prediction,
    Games,
    Pc,
    Twitch,
    Data,
    Help,
    About,
}

impl Section {
    fn title(self) -> &'static str {
        match self {
            Section::Overlay => "Overlay",
            Section::Prediction => "Question and answers",
            Section::Games => "Games",
            Section::Pc => "Startup and updates",
            Section::Twitch => "Twitch",
            Section::Data => "Your data",
            Section::Help => "Help",
            Section::About => "About",
        }
    }

    /// Its picture in the list, from Windows' colour emoji.
    fn emoji(self) -> &'static str {
        match self {
            Section::Overlay => "🎨",
            Section::Prediction => "💬",
            Section::Games => "⚔️",
            Section::Pc => "💻",
            Section::Twitch => "📺",
            Section::Data => "🗑️",
            Section::Help => "❓",
            Section::About => "ℹ️",
        }
    }
}

/// The moment the Overlay page's sample shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Open,
    Locked,
    Result,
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
    /// The Help topic that's open, if any.
    help_open: Option<usize>,
    remove_armed: bool,
    /// The last kills and deaths counts picked, so switching back keeps them.
    last_n: (u8, u8),
    board: Scoreboard,
    sample: Scoreboard,
    /// The small card beside Custom's pickers.
    /// The custom colour rows sit under the preview, in its own column.
    colours_beside: bool,
    /// The Shape and Finish pickers' small cards.
    shape_samples: [Scoreboard; 11],
    finish_samples: [Scoreboard; 3],
    demo: Demo,
    /// The Overlay page's sample: the moment it shows, and when its
    /// coming and going started, while it plays.
    stage: Stage,
    playing: Option<f64>,
    /// The window is wide enough for side-by-side columns (`WIDE`). It
    /// always is at `MIN_SIZE` or more; the one column stays as a fallback.
    wide: bool,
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
    /// The overlay guide was put away ("Got it") until the overlay next opens.
    overlay_guide_done: bool,
    overlay_board: Scoreboard,
    /// The overlay's card coming and going, when it hides during the game.
    overlay_presence: board::Presence,
    /// The shape the overlay window was last sized for.
    overlay_shape: Option<theme::CardShape>,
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
    /// Opened on Settings' Overlay page, for a look at it in a test.
    #[cfg(test)]
    pub fn on_overlay_page(mut self) -> Self {
        if let Some(snap) = self.bridge.snapshot() {
            self.open_page(Page::Settings, &snap);
        }
        self.section = Some(Section::Overlay);
        self
    }

    /// Home with the overlay window open.
    #[cfg(test)]
    pub fn with_overlay_open(mut self) -> Self {
        self.overlay = true;
        self
    }

    /// As `on_overlay_page`, on About.
    #[cfg(test)]
    pub fn on_about_page(mut self) -> Self {
        self = self.on_overlay_page();
        self.section = Some(Section::About);
        self
    }

    pub fn new(bridge: Bridge, start: Start) -> Self {
        Self {
            bridge,
            snap: None,
            page: Page::Home,
            section: None,
            draft: AppSettings::default(),
            title_edit: String::new(),
            disconnect_armed: false,
            help_open: None,
            remove_armed: false,
            last_n: BET_DEFAULT_N,
            board: Scoreboard::default(),
            sample: Scoreboard::default(),
            colours_beside: false,
            shape_samples: Default::default(),
            finish_samples: Default::default(),
            demo: Demo::new(),
            stage: Stage::Open,
            playing: None,
            wide: false,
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
            overlay_guide_done: false,
            overlay_board: Scoreboard::default(),
            overlay_presence: board::Presence::default(),
            overlay_shape: None,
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

    /// Onto another Settings page: what's half typed on this one is kept.
    fn go_section(&mut self, section: Section) {
        self.commit_title();
        self.commit_labels();
        if self.colors_changed.take().is_some() {
            self.save();
        }
        self.disconnect_armed = false;
        self.remove_armed = false;
        self.section = Some(section);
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
            if self.section.take().is_some() && !self.wide {
                self.disconnect_armed = false;
                self.remove_armed = false;
                return;
            }
        }
        self.section = None;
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
            // Wide, the sidebar says which page is open.
            (Page::Settings, ..) if self.wide => "Settings",
            (Page::Settings, ..) => self.section.map_or("Settings", Section::title),
            (Page::Bet, ..) => "Next game",
            (_, Some(_), _) => "Approve on Twitch",
            _ => "",
        };
        self.header(ui, header, snap, crumb, look);

        let mut body_rect = Rect::from_min_max(pos2(full.left(), header.bottom()), full.max);
        self.wide = full.width() >= WIDE;
        let home = self.page == Page::Home && snap.login.is_none() && snap.onboarded;
        if self.wide && self.page == Page::Settings {
            self.settings_wide(ui, body_rect, snap, look);
        } else if self.wide && home {
            self.home_wide(ui, body_rect, snap, look);
        } else if self.wide && self.page == Page::Home && snap.login.is_none() && !snap.onboarded {
            self.setup_wide(ui, body_rect, snap, look);
        } else {
            if self.wide {
                // One column, kept to a readable width in the middle.
                let w = (COLUMN + 2.0 * GUTTER).min(body_rect.width());
                body_rect = Rect::from_center_size(pos2(body_rect.center().x, body_rect.center().y), vec2(w, body_rect.height()));
            }
            self.narrow_body(ui, body_rect, snap, look);
        }

        fastframe_titlebar::controls(
            ui,
            &fastframe_titlebar::Style { icon: ink_dim(), button: look.page[0], header_height: HEADER },
            &fastframe_titlebar::Labels::default(),
        );
        fastframe_titlebar::resize(ui);
    }

    /// The pages in one column, as in a narrow window.
    fn narrow_body(&mut self, ui: &mut Ui, mut body_rect: Rect, snap: &Snapshot, look: &Look) {
        // The Overlay page keeps its sample in sight while its pickers scroll.
        if self.page == Page::Settings && self.section == Some(Section::Overlay) {
            self.colours_beside = false;
            let band = Rect::from_min_size(body_rect.min, vec2(body_rect.width(), PREVIEW_H));
            ui.scope_builder(UiBuilder::new().max_rect(band.shrink2(vec2(GUTTER, 0.0))), |ui| {
                ui.add_space(8.0);
                self.overlay_preview(ui, look, 150.0);
            });
            ui.painter().line_segment([pos2(band.left(), band.bottom() - 0.5), pos2(band.right(), band.bottom() - 0.5)], egui::Stroke::new(1.0, look.pill_rim));
            body_rect.min.y = band.bottom();
        }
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
    }

    /// Settings in a wide window: its pages down a sidebar, the open one
    /// beside it, and for Overlay the sample in a column of its own.
    fn settings_wide(&mut self, ui: &mut Ui, body: Rect, snap: &Snapshot, look: &Look) {
        let section = *self.section.get_or_insert(Section::Overlay);
        let side = Rect::from_min_size(body.min, vec2(SIDEBAR_W, body.height()));
        ui.painter().rect_filled(side, 0, Color32::from_black_alpha(36));
        ui.painter().vline(side.right() - 0.5, side.y_range(), egui::Stroke::new(1.0, look.pill_rim));
        ui.scope_builder(UiBuilder::new().max_rect(side), |ui| {
            egui::ScrollArea::vertical().id_salt("settings sidebar").auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::NONE.inner_margin(egui::Margin { left: 12, right: 12, top: 8, bottom: 24 }).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for (group, pages) in [("STREAM", &[Section::Overlay, Section::Prediction, Section::Games][..]), ("APP", &[Section::Pc, Section::Twitch, Section::Data, Section::Help, Section::About][..])] {
                        eyebrow(ui, group);
                        ui.add_space(6.0);
                        for &page in pages {
                            if nav_row(ui, page, page == section).clicked() && page != section {
                                self.go_section(page);
                            }
                        }
                        ui.add_space(18.0);
                    }
                });
            });
        });

        let mut content = Rect::from_min_max(pos2(side.right(), body.top()), body.max);
        if section == Section::Overlay {
            let pw = (content.width() * 0.45).clamp(320.0, 560.0);
            if content.width() - pw >= 420.0 {
                let column = Rect::from_min_max(pos2(content.right() - pw, content.top()), content.max);
                ui.painter().vline(column.left() + 0.5, column.y_range(), egui::Stroke::new(1.0, look.pill_rim));
                ui.scope_builder(UiBuilder::new().max_rect(column), |ui| {
                    egui::ScrollArea::vertical().id_salt("settings preview").auto_shrink([false, false]).show(ui, |ui| {
                        egui::Frame::NONE.inner_margin(egui::Margin { left: 24, right: 24, top: 16, bottom: 24 }).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            eyebrow(ui, "PREVIEW");
                            ui.add_space(10.0);
                            let h = (ui.available_height() - 400.0).clamp(120.0, 300.0);
                            self.overlay_preview(ui, look, h);
                            ui.add_space(12.0);
                            para(ui, "Each change shows here first. Open, Locked and Result show the card at each moment; In and out plays it leaving and coming back.", ink_faint());
                            ui.add_space(20.0);
                            self.colour_pickers(ui, look, 8.0);
                        });
                    });
                });
                content.max.x = column.left();
                self.colours_beside = true;
            } else {
                self.colours_beside = false;
                let band = Rect::from_min_size(content.min, vec2(content.width(), PREVIEW_H));
                ui.scope_builder(UiBuilder::new().max_rect(band.shrink2(vec2(24.0, 0.0))), |ui| {
                    ui.add_space(8.0);
                    self.overlay_preview(ui, look, 150.0);
                });
                ui.painter().hline(band.x_range(), band.bottom() - 0.5, egui::Stroke::new(1.0, look.pill_rim));
                content.min.y = band.bottom();
            }
        }
        // Wide enough for three tiles a row, never so wide they swell.
        content.max.x = content.max.x.min(content.left() + PAGE_W + 48.0);
        ui.scope_builder(UiBuilder::new().max_rect(content), |ui| {
            egui::ScrollArea::vertical().id_salt(("settings wide", section as u8)).auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::NONE.inner_margin(egui::Margin { left: 24, right: 24, top: 12, bottom: 32 }).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if section != Section::Overlay {
                        theme::text(ui.painter(), ui.cursor().min + vec2(0.0, 14.0), Align2::LEFT_CENTER, section.title(), bold(L), ink_text());
                        ui.add_space(40.0);
                    }
                    self.settings_page(ui, snap, look);
                    if section == Section::About {
                        ui.add_space(24.0);
                        support_card(ui, look);
                    }
                });
            });
        });
    }

    /// Home in a wide window: the card and what controls it on the left,
    /// recent games on the right.
    fn home_wide(&mut self, ui: &mut Ui, body: Rect, snap: &Snapshot, look: &Look) {
        // A wide style (a scorebug, a tote board) gets a wider column, so its
        // card isn't a thin strip; recent games keep at least 360.
        let card_w = (300.0 * board::shape_aspect(&board_of(snap), look)).clamp(HOME_W, (body.width() - 360.0 - 2.0 * GUTTER).max(HOME_W));
        let left = Rect::from_min_size(body.min, vec2((card_w + 2.0 * GUTTER).min(body.width() * 0.66), body.height()));
        let right = Rect::from_min_max(pos2(left.right(), body.top()), body.max);
        ui.painter().vline(right.left() + 0.5, right.y_range(), egui::Stroke::new(1.0, look.pill_rim));
        ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
            egui::ScrollArea::vertical().id_salt("home left").auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::NONE.inner_margin(egui::Margin { left: GUTTER as i8, right: GUTTER as i8, top: 8, bottom: 32 }).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.main_top(ui, snap, look);
                });
            });
        });
        ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
            egui::ScrollArea::vertical().id_salt("home right").auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::NONE.inner_margin(egui::Margin { left: 24, right: 24, top: 8, bottom: 32 }).show(ui, |ui| {
                    ui.set_width(ui.available_width().min(PAGE_W + 120.0));
                    if self.overlay {
                        ui.add_space(8.0);
                        self.overlay_guide(ui, look);
                        ui.add_space(24.0);
                    }
                    eyebrow(ui, "RECENT GAMES");
                    if snap.history.is_empty() {
                        ui.add_space(8.0);
                        para(ui, "Each game with a prediction shows up here, with how it went.", ink_faint());
                    }
                    main_history(ui, snap);
                });
            });
        });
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
                self.overlay_guide_done = false;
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
        // Small enough that Start shows without scrolling: about 400 of the
        // visible height goes to the words, the steps and Start.
        let aspect = board::aspect(&self.demo.board());
        let fit = ((ui.clip_rect().height() - 400.0) * aspect / ui.available_width()).clamp(0.4, 0.78);
        let rect = card_rect_at(ui, fit, aspect);
        self.setup_card(ui, rect, snap, look);
        ui.add_space(16.0);
        self.setup_steps(ui, snap);
    }

    /// The first screen in a wide window: the sample card on the left, what
    /// to do on the right, side by side so nothing scrolls.
    fn setup_wide(&mut self, ui: &mut Ui, body: Rect, snap: &Snapshot, look: &Look) {
        let col = HOME_W;
        let gap = 56.0;
        let aspect = board::aspect(&self.demo.board());
        let card_w = HOME_W.min((body.height() - 64.0) * aspect).min(body.width() - col - gap - 2.0 * GUTTER).max(200.0);
        let card_h = card_w / aspect;
        let x0 = body.center().x - (card_w + gap + col) / 2.0;
        let top = body.top() + ((body.height() - card_h) / 2.0).max(16.0);
        let card = Rect::from_min_size(pos2(x0, top), vec2(card_w, card_h));
        self.setup_card(ui, card, snap, look);
        let right = Rect::from_min_max(pos2(card.right() + gap, top), pos2(card.right() + gap + col, body.bottom()));
        ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
            ui.set_width(col);
            heading(ui, "Let chat predict every game.");
            ui.add_space(8.0);
            para(ui, "It opens, locks and pays out by itself.", ink_dim());
            ui.add_space(32.0);
            self.setup_steps(ui, snap);
        });
    }

    /// A sample bet that moves like a live one, only while the window has
    /// focus.
    fn setup_card(&mut self, ui: &mut Ui, rect: Rect, snap: &Snapshot, look: &Look) {
        let t = ui.input(|i| i.time);
        if ui.input(|i| i.viewport().focused.unwrap_or(true)) {
            ui.ctx().request_repaint_after(self.demo.advance(t));
        }
        let b = self.demo.board();
        self.sample.show(ui, rect, &b, &look.in_window(), &snap.settings.icons);
    }

    /// Connect Twitch, Open League, then Start.
    fn setup_steps(&mut self, ui: &mut Ui, snap: &Snapshot) {
        let tw = &snap.twitch;
        let sub = if tw.connected { format!("Signed in as {}", tw.login) } else { "The channel you stream on".into() };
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

/// Recent games, one group per stream: a gap of SESSION_GAP_MS starts a new
/// one. Each group's header says when, and how it went.
fn main_history(ui: &mut Ui, snap: &Snapshot) {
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

fn bet_short(b: &Bet) -> String {
    match b {
        Bet::Win => "Win or lose".into(),
        Bet::Kills { n } => format!("{n}+ kills"),
        Bet::Deaths { n } => format!("{n}+ deaths"),
    }
}

impl App {
    fn main_screen(&mut self, ui: &mut Ui, snap: &Snapshot, look: &Look) {
        self.main_top(ui, snap, look);
        main_history(ui, snap);
    }

    /// The card, refund or the overlay sample, the next game and updates.
    fn main_top(&mut self, ui: &mut Ui, snap: &Snapshot, look: &Look) {
        let st = status(snap);
        let b = board_of(snap);
        if matches!(b.phase, Phase::Open { .. }) {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        self.twitch_alert(ui, snap, look);
        self.whats_new_banner(ui, look);
        // The card as it looks on stream, in the style picked in Settings.
        let rect = card_rect_at(ui, 1.0, board::shape_aspect(&b, look));
        self.board.show(ui, rect, &b, look, &snap.settings.icons);
        ui.add_space(16.0);

        if st.live {
            self.hold_to_refund(ui, look);
            ui.add_space(16.0);
        } else {
            self.hold_from = None;
            // While the overlay is open: what that window is, why it's empty,
            // and how it gets on stream (the README's OBS steps). In a wide
            // window it's at the top of the right column instead.
            if self.overlay && !self.wide {
                self.overlay_guide(ui, look);
                ui.add_space(16.0);
            }
        }

        // The next game's bet, and Pause. Pausing stops the next prediction,
        // never the one already open.
        self.next_game(ui, snap, look);
        self.update_row(ui, st.live);
    }

    /// The overlay's own window, explained: it's see-through and empty until
    /// a prediction opens, how to add it to OBS, and a sample card to place it.
    fn overlay_guide(&mut self, ui: &mut Ui, look: &Look) {
        if self.overlay_guide_done {
            return;
        }
        egui::Frame::NONE.fill(look.panel).corner_radius(18).inner_margin(16).show(ui, |ui| {
            label_strong(ui, "The overlay is open in its own window");
            ui.add_space(6.0);
            para(ui, "It's see-through and stays empty until a prediction opens, so nothing shows on stream while there's nothing to vote on.", ink_faint());
            ui.add_space(10.0);
            label_strong(ui, "Put it on stream");
            ui.add_space(4.0);
            para(ui, "In OBS, add a Game Capture source. Set Mode to Capture specific window, pick Prediction overlay, and tick Allow Transparency.", ink_faint());
            ui.add_space(6.0);
            para(ui, "A black box instead? Click the overlay window, press G for a green background, capture it with Window Capture and add a Chroma Key filter.", ink_faint());
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let text = if self.overlay_sample { "Stop the sample" } else { "Show a sample card" };
                if pill(ui, text, None, Kind::Quiet, true, false).on_hover_text("A moving sample card on the overlay, to place it in OBS. It stops by itself when a prediction opens.").clicked() {
                    self.overlay_sample = !self.overlay_sample;
                }
                if pill(ui, "Got it", None, Kind::Quiet, true, false).on_hover_text("Hides this until you next open the overlay").clicked() {
                    self.overlay_guide_done = true;
                }
            });
        });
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
            Some(Section::Overlay) => self.overlay_section(ui, look),
            Some(Section::Prediction) => self.prediction_section(ui),
            Some(Section::Games) => self.games_section(ui),
            Some(Section::Pc) => self.pc_section(ui),
            Some(Section::Twitch) => self.twitch_section(ui, snap),
            Some(Section::Data) => self.data_section(ui, snap),
            Some(Section::Help) => self.help_page(ui, look),
            Some(Section::About) => self.about_section(ui),
        }
    }

    /// Settings' first page: a link to each page, with what it's set to now.
    fn settings_list(&mut self, ui: &mut Ui, snap: &Snapshot, look: &Look) {
        let d = &self.draft;
        // The style, its colours when they aren't its own, and whether it hides.
        let mut overlay = vec![style_name(d.colors.shape)];
        if d.colors.look().palette != Palette::Signature {
            overlay.push(palette_name(d.colors.look().palette));
        }
        if d.overlay_hide {
            overlay.push("hides during games");
        }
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
            (Section::Overlay, overlay.join(" · ")),
            (Section::Prediction, format!("{a} or {b} · {window} to predict{}", if d.quiet_cancel { " · refunds if quiet" } else { "" })),
            (Section::Games, games),
        ];
        let app = [
            (Section::Pc, pc),
            (Section::Twitch, twitch),
            (Section::Data, "Remove everything from this PC".to_string()),
            (Section::Help, "How to use it, and what to do if it doesn't work".to_string()),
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

        ui.add_space(24.0);
        let mut quiet = self.draft.quiet_cancel;
        if toggle_row(ui, "Refund if chat is quiet", &mut quiet) {
            self.draft.quiet_cancel = quiet;
            self.save();
        }
        if quiet {
            ui.add_space(4.0);
            label_strong(ui, "At least this many people");
            ui.add_space(8.0);
            const MINS: [(u32, &str); 4] = [(2, "2"), (3, "3"), (5, "5"), (10, "10")];
            let sel = MINS.iter().position(|(n, _)| *n == self.draft.quiet_min);
            let labels: Vec<&str> = MINS.iter().map(|(_, l)| *l).collect();
            if let Some(i) = segments(ui, "quiet min", &labels, sel) {
                self.draft.quiet_min = MINS[i].0;
                self.save();
            }
            ui.add_space(4.0);
            para(ui, "When betting closes with fewer people than this, or with nobody on one side, everyone gets their points back. No result shows on stream: the overlay just waits for the next game.", ink_faint());
        } else {
            para(ui, "Every prediction plays out, however few people join in.", ink_faint());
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

    /// The Overlay page's sample, pinned above it: the picked style in its
    /// look, at the moment picked below it, or coming and going.
    fn overlay_preview(&mut self, ui: &mut Ui, look: &Look, card_h: f32) {
        let t = ui.input(|i| i.time);
        if self.stage == Stage::Open && ui.input(|i| i.viewport().focused.unwrap_or(true)) {
            ui.ctx().request_repaint_after(self.demo.advance(t));
        }
        let mut b = self.demo.board();
        b.phase = match self.stage {
            Stage::Open => b.phase,
            Stage::Locked => Phase::Locked,
            Stage::Result => Phase::Final { first_won: true },
        };
        // Coming and going: out, a beat away, then back in.
        let reveal = self.playing.and_then(|at| {
            let s = t - at;
            let away = board::EXIT_SECS + 0.5;
            let reveal = |shown: bool, s: f64, secs: f64| board::Reveal { shown, moved: (s / secs).min(1.0) as f32, secs: s, next: None };
            if s < away {
                Some(reveal(false, s, board::EXIT_SECS))
            } else if s < away + 1.6 {
                Some(reveal(true, s - away, board::ENTER_SECS))
            } else {
                None
            }
        });
        if reveal.is_some() {
            ui.ctx().request_repaint();
        } else {
            self.playing = None;
        }
        let card_h = card_h.min(ui.available_width() / board::shape_aspect(&b, look));
        let (room, _) = ui.allocate_exact_size(vec2(ui.available_width(), card_h), Sense::hover());
        let rect = fit(room, board::shape_aspect(&b, look));
        let icons = self.draft.icons.clone();
        self.sample.show_coming(ui, rect, &b, look, &icons, reveal);
        ui.add_space(10.0);
        let sel = if self.playing.is_some() { 3 } else { self.stage as usize };
        match segments(ui, "preview stage", &["Open", "Locked", "Result", "In and out"], Some(sel)) {
            Some(0) => self.stage = Stage::Open,
            Some(1) => self.stage = Stage::Locked,
            Some(2) => self.stage = Stage::Result,
            Some(_) => self.playing = Some(t),
            None => {}
        }
    }

    /// Overlay: its style, how that style looks, and when it's on stream.
    /// The sample above shows each change.
    fn overlay_section(&mut self, ui: &mut Ui, look: &Look) {
        let gap = 8.0;
        self.style_pickers(ui, look, gap);
        ui.add_space(20.0);
        eyebrow(ui, &format!("LOOK FOR {}", style_name(self.draft.colors.shape).to_uppercase()));
        para(ui, "Each style keeps its own colours and font.", ink_faint());
        ui.add_space(12.0);
        if !self.colours_beside {
            self.colour_pickers(ui, look, gap);
            ui.add_space(12.0);
        }
        self.font_pickers(ui, look, gap);
        if self.draft.colors.shape.themed() {
            ui.add_space(12.0);
            self.finish_pickers(ui, look, gap);
        }
        ui.add_space(12.0);
        self.icon_pickers(ui, look, gap);
        ui.add_space(20.0);
        self.on_stream(ui);
        ui.add_space(16.0);
        para(ui, "Saved as you pick. The app's window takes the picked style's colours and font too.", ink_faint());
    }

    /// The styles, by kind: tiles with the sample in each style's own look.
    fn style_pickers(&mut self, ui: &mut Ui, look: &Look, gap: f32) {
        let b = self.demo.board();
        let icons = self.draft.icons.clone();
        eyebrow(ui, "STYLE");
        let w = (ui.available_width() - 2.0 * gap) / 3.0;
        for (group, shapes) in STYLES {
            ui.add_space(4.0);
            para(ui, group, ink_faint());
            ui.add_space(6.0);
            for chunk in shapes.chunks(3) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for &(shape, name) in chunk {
                        let i = core_bot::store::Shape::ALL.iter().position(|s| *s == shape).unwrap_or(0);
                        let on = self.draft.colors.shape == shape;
                        let (cell, resp) = pick_tile(ui, vec2(w, 132.0), name, on);
                        let fill = look.panel;
                        ui.painter().rect_filled(cell, CornerRadius::same(18), if resp.hovered() && !on { theme::lerp_color(fill, TEXT, 0.06) } else { fill });
                        tile_outline(ui.painter(), cell, on, look);
                        let each = Look::of(&Colors { shape, ..self.draft.colors });
                        let card = fit(Rect::from_min_max(cell.min + vec2(14.0, 12.0), pos2(cell.max.x - 14.0, cell.max.y - 34.0)), board::shape_aspect(&b, &each));
                        // Drawn in a child: in the row's own layout the card would take room
                        // after the tile, an extra gap each.
                        self.shape_samples[i].show(&mut ui.new_child(UiBuilder::new().max_rect(card).id_salt(("shape", i))), card, &b, &each, &icons);
                        theme::text(ui.painter(), pos2(cell.center().x, cell.bottom() - 18.0), Align2::CENTER_CENTER, name, bold(14.0), look.dim);
                        if resp.clicked() && !on {
                            self.draft.colors.shape = shape;
                            self.save();
                        }
                    }
                });
                ui.add_space(gap);
            }
        }
    }

    /// The picked style's colours as chips: its own first, the ready-made
    /// palettes, then Custom, which opens a picker for the card and each side.
    fn colour_pickers(&mut self, ui: &mut Ui, look: &Look, gap: f32) {
        let shape = self.draft.colors.shape;
        let themed = shape.themed();
        let s = *self.draft.colors.look();
        label_strong(ui, "Colours");
        ui.add_space(8.0);
        // Dial and Bar's own colours are Neutral's.
        let shown: Vec<(Palette, &str)> = PALETTES.into_iter().filter(|(p, _)| !(themed && *p == Palette::Neutral)).chain([(Palette::Custom, "Custom")]).collect();
        // Chips: each palette's card colour with its two sides as a dot.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            for &(palette, name) in &shown {
                let mut each = Look::of(&Colors::with(shape, StyleLook { palette, ..s }));
                if palette == Palette::Signature && !themed {
                    let (card, ink, sides) = board::signature(shape);
                    each.card[0] = card;
                    each.text = ink;
                    each.sides[0].fill = sides[0];
                    each.sides[1].fill = sides[1];
                }
                let on = s.palette == palette;
                let words = ui.painter().layout_no_wrap(name.into(), bold(14.0), each.text).size().x;
                let (chip, resp) = ui.allocate_exact_size(vec2(12.0 + 20.0 + 8.0 + words + 14.0, 36.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
                if resp.hovered() && !on {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let p = ui.painter();
                let round = CornerRadius::same(18);
                let fill = each.card[0];
                p.rect_filled(chip, round, if resp.hovered() && !on { theme::lerp_color(fill, TEXT, 0.08) } else { fill });
                if on {
                    p.rect_stroke(chip, round, egui::Stroke::new(2.0, ink_text()), egui::StrokeKind::Inside);
                } else {
                    p.rect_stroke(chip, round, egui::Stroke::new(1.0, wash(0.18)), egui::StrokeKind::Inside);
                }
                // The dot: first side on the left half, second on the right.
                let c = pos2(chip.left() + 22.0, chip.center().y);
                for (k, side) in each.sides.iter().enumerate() {
                    let half = if k == 0 { Rect::from_min_max(pos2(c.x - 10.0, c.y - 10.0), pos2(c.x, c.y + 10.0)) } else { Rect::from_min_max(pos2(c.x, c.y - 10.0), pos2(c.x + 10.0, c.y + 10.0)) };
                    p.with_clip_rect(half.intersect(p.clip_rect())).circle_filled(c, 10.0, side.fill);
                }
                theme::text(p, pos2(chip.left() + 40.0, chip.center().y), Align2::LEFT_CENTER, name, bold(14.0), each.text);
                if resp.clicked() && !on {
                    self.draft.colors.look_mut().palette = palette;
                    self.save();
                }
            }
        });

        // Custom's pickers, once it's picked.
        if s.palette == Palette::Custom {
            ui.add_space(16.0);
            self.custom_colours(ui, look, gap);
        }
    }

    /// Custom's three colours, the card's and each side's, each a row with
    /// what it colours and a picker. Picking one switches to Custom; the
    /// preview shows it in the picked style.
    fn custom_colours(&mut self, ui: &mut Ui, look: &Look, gap: f32) {
        let shape = self.draft.colors.shape;
        let s = *self.draft.colors.look();
        let custom = Look::of(&Colors::with(shape, StyleLook { palette: Palette::Custom, ..s }));
        para(ui, "The card, then each side.", ink_faint());
        ui.add_space(8.0);
        let w = ui.available_width();
        let pad = 0.0;
        let (block, _) = ui.allocate_exact_size(vec2(w, 3.0 * 52.0 + 2.0 * gap), Sense::hover());
        let left = block.left();
        let top = block.top();
        let _ = pad;
        let mut changed = false;
        for k in 0..3 {
            let cell = Rect::from_min_size(pos2(left, top + k as f32 * (52.0 + gap)), vec2(block.right() - left, 52.0));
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
            let l = self.draft.colors.look_mut();
            let (value, hint) = match k {
                0 => (&mut l.card, "The card's colour. Very light colours are darkened so the words stay readable."),
                1 => (&mut l.custom[0], "The first side's colour"),
                _ => (&mut l.custom[1], "The second side's colour"),
            };
            changed |= egui::color_picker::color_edit_button_srgb(&mut inner, value).on_hover_text(hint).changed();
        }
        if changed {
            // Picking a colour here means using Custom.
            self.draft.colors.look_mut().palette = Palette::Custom;
            self.colors_changed = Some(ui.input(|i| i.time));
        }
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
    }

    /// The picked style's font: its own first, then small tiles each showing
    /// a number in that font with its name under it.
    fn font_pickers(&mut self, ui: &mut Ui, look: &Look, gap: f32) {
        let shape = self.draft.colors.shape;
        let themed = shape.themed();
        let current = self.draft.colors.look().font;
        let own = if themed { theme::Font::Classic } else { board::own_font(shape) };
        // The tote board writes everything in its lights' dots, so no font
        // changes it: the tiles show greyed out and can't be picked.
        let locked = shape == theme::CardShape::Tote;
        label_strong(ui, "Font");
        if locked {
            ui.add_space(4.0);
            para(ui, "The tote board's lights only have their dot font.", ink_faint());
        }
        ui.add_space(8.0);
        // Dial and Bar's own font is Classic.
        let shown: Vec<(Option<theme::Font>, &str)> = FONTS.into_iter().filter(|(f, _)| !(themed && *f == Some(theme::Font::Classic))).collect();
        let w = (ui.available_width() - 2.0 * gap) / 3.0;
        ui.scope(|ui| {
        if locked {
            ui.disable();
        }
        for row in shown.chunks(3) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &(pick, name) in row {
                    let on = !locked && current == pick;
                    let font = pick.unwrap_or(own);
                    let (cell, resp) = pick_tile(ui, vec2(w, 84.0), name, on);
                    let p = ui.painter();
                    let fill = look.card[0];
                    p.rect_filled(cell, CornerRadius::same(18), if resp.hovered() && !on { theme::lerp_color(fill, TEXT, 0.06) } else { fill });
                    tile_outline(p, cell, on, look);
                    // At most 28 px, smaller where a wide font needs it to fit inside the tile.
                    let wide = p.layout_no_wrap("29,650".into(), theme::card_font(font, 28.0), look.text).size().x;
                    let size = 28.0 * ((cell.width() - 28.0) / wide).min(1.0);
                    theme::text(p, pos2(cell.center().x, cell.top() + 34.0), Align2::CENTER_CENTER, "29,650", theme::card_font(font, size), look.text);
                    theme::text(p, pos2(cell.center().x, cell.top() + 64.0), Align2::CENTER_CENTER, name, bold(14.0), look.dim);
                    if resp.clicked() && !on && !locked {
                        self.draft.colors.look_mut().font = pick;
                        self.save();
                    }
                }
            });
            ui.add_space(gap);
        }
        });
    }

    /// Dial and Bar's finish: tiles on both sides' colours, so Glass shows
    /// what it lets through.
    fn finish_pickers(&mut self, ui: &mut Ui, look: &Look, gap: f32) {
        const FINISHES: [(theme::Finish, &str); 3] = [(theme::Finish::Solid, "Solid"), (theme::Finish::Glass, "Glass"), (theme::Finish::Cute, "Cute")];
        let b = self.demo.board();
        let icons = self.draft.icons.clone();
        label_strong(ui, "Finish");
        ui.add_space(8.0);
        let w = (ui.available_width() - 2.0 * gap) / 3.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (i, &(finish, name)) in FINISHES.iter().enumerate() {
                let on = self.draft.colors.look().finish == finish;
                let (cell, resp) = pick_tile(ui, vec2(w, 132.0), name, on);
                let p = ui.painter();
                let round = CornerRadius::same(18);
                let dim = |c: Color32| theme::lerp_color(c, Color32::BLACK, if resp.hovered() && !on { 0.35 } else { 0.45 });
                for (k, side) in look.sides.iter().enumerate() {
                    let half = if k == 0 { Rect::from_min_max(cell.min, pos2(cell.center().x, cell.max.y)) } else { Rect::from_min_max(pos2(cell.center().x, cell.min.y), cell.max) };
                    p.with_clip_rect(half.intersect(p.clip_rect())).rect_filled(cell, round, dim(side.fill));
                }
                tile_outline(p, cell, on, look);
                let each = Look { finish, ..*look };
                let card = fit(Rect::from_min_max(cell.min + vec2(12.0, 10.0), pos2(cell.max.x - 12.0, cell.max.y - 34.0)), board::shape_aspect(&b, &each));
                self.finish_samples[i].show(&mut ui.new_child(UiBuilder::new().max_rect(card).id_salt(("finish", i))), card, &b, &each, &icons);
                theme::text(ui.painter(), pos2(cell.center().x, cell.bottom() - 18.0), Align2::CENTER_CENTER, name, bold(14.0), TEXT);
                if resp.clicked() && !on {
                    self.draft.colors.look_mut().finish = finish;
                    self.save();
                }
            }
        });
        ui.add_space(gap);
    }

    /// Icons: each changeable one in a box. Click a box and press Win + . for
    /// the Windows emoji panel; an empty box shows (and keeps) the default.
    fn icon_pickers(&mut self, ui: &mut Ui, look: &Look, gap: f32) {
        label_strong(ui, "Icons");
        ui.add_space(8.0);
        let cols = 4;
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
        para(ui, "Every style uses these. Click a box, then press Win + . to pick any emoji; clear it to get the default back.", ink_faint());
    }

    /// When the overlay shows, and a sample on it for placing it in OBS.
    fn on_stream(&mut self, ui: &mut Ui) {
        eyebrow(ui, "ON STREAM");
        let mut hide = self.draft.overlay_hide;
        if toggle_row(ui, "Hide during the game", &mut hide) {
            self.draft.overlay_hide = hide;
            self.save();
        }
        if hide {
            ui.add_space(4.0);
            label_strong(ui, "Result stays up for");
            ui.add_space(8.0);
            const HOLDS: [(u32, &str); 3] = [(10, "10s"), (30, "30s"), (60, "1m")];
            let sel = HOLDS.iter().position(|(s, _)| *s == self.draft.overlay_hold_secs);
            let labels: Vec<&str> = HOLDS.iter().map(|(_, l)| *l).collect();
            if let Some(i) = segments(ui, "overlay hold", &labels, sel) {
                self.draft.overlay_hold_secs = HOLDS[i].0;
                self.save();
            }
            ui.add_space(4.0);
            para(ui, "The card comes in when a prediction opens and goes 5 seconds after it locks. It comes back with the result, then goes until the next one.", ink_faint());
        } else {
            para(ui, "The card stays on stream all the time, between predictions too.", ink_faint());
        }
        ui.add_space(12.0);
        let text = if self.overlay_sample { "Stop the overlay sample" } else { "Show a sample on the overlay" };
        if pill(ui, text, None, Kind::Quiet, true, true).on_hover_text("Opens the overlay with a moving sample card, to place it in OBS. It stops by itself when a prediction opens.").clicked() {
            self.overlay_sample = !self.overlay_sample;
            if self.overlay_sample {
                self.overlay = true;
            }
        }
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
            self.overlay_shape = None;
            return;
        }
        // Its size at 100%, in its shape; resized when the shape changes.
        let natural = board::natural_size(look.shape);
        let reshape = self.overlay_shape.is_some_and(|was| was != look.shape);
        self.overlay_shape = Some(look.shape);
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
        let (hide, hold) = (self.draft.overlay_hide, f64::from(self.draft.overlay_hold_secs));
        let (board, presence, chroma, open) = (&mut self.overlay_board, &mut self.overlay_presence, &mut self.chroma, &mut self.overlay);
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("prediction-overlay"),
            egui::ViewportBuilder::default()
                .with_title("Prediction overlay")
                .with_icon(crate::tray::window_icon())
                // See-through around the card, for OBS's Game Capture with
                // Allow Transparency.
                .with_transparent(true)
                .with_inner_size(natural)
                .with_min_inner_size([160.0, 60.0]),
            |ui, _class| {
                if reshape {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(natural));
                }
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
                    // Nothing for chat to bet on: nothing on stream. While the
                    // window is the one selected (just opened, or clicked), a
                    // note says why it's empty; it goes when you click away.
                    if b.is_none() && ui.input(|i| i.viewport().focused.unwrap_or(false)) {
                        let r = ui.max_rect().shrink(6.0);
                        ui.painter().rect_filled(r, CornerRadius::same(12), Color32::from_black_alpha(215));
                        let note = "Prediction overlay\nEmpty until a prediction opens. Add this window to OBS; this note hides when you click away.";
                        let galley = ui.painter().layout(note.into(), body(13.0), TEXT, r.width() - 20.0);
                        let at = r.center() - galley.size() / 2.0;
                        ui.painter().galley(at, galley, TEXT);
                    }
                    if let Some(b) = &b {
                        let rect = ui.max_rect();
                        // Hidden during the game, if the streamer wants: still
                        // drawn, unseen, so the result's wipe plays on its return.
                        let now = ui.input(|i| i.time);
                        let reveal = presence.update(&b.phase, now, hide, hold);
                        if reveal.moving() {
                            ui.ctx().request_repaint();
                        } else if let Some(next) = reveal.next {
                            ui.ctx().request_repaint_after(Duration::from_secs_f64(next));
                        }
                        board.show_coming(ui, rect, b, look, &icons, Some(reveal));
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

/// A row for a card `scale` of the column wide, `aspect` wide over tall.
fn card_rect_at(ui: &mut Ui, scale: f32, aspect: f32) -> Rect {
    let w = ui.available_width() * scale;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), w / aspect), Sense::hover());
    Rect::from_center_size(row.center(), vec2(w, row.height()))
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

/// Help topics: a picture, the question as a user would ask it, and a few
/// short steps. Words match the buttons in the app.
const HELP: &[(&str, &str, &[&str])] = &[
    ("🚀", "How do I start?", &[
        "Click Connect Twitch and sign in with the account you stream on.",
        "Open League.",
        "Queue up. A prediction opens in champ select and pays out when the game ends.",
    ]),
    ("📺", "How do I put it on stream?", &[
        "Click Overlay at the top of the app.",
        "In OBS, add a Game Capture. Pick Capture specific window, then Prediction overlay.",
        "Tick Allow Transparency.",
        "Black box instead? Click the overlay, press G, capture it with Window Capture and add a Chroma Key filter.",
    ]),
    ("🛡️", "Windows says it protected my PC", &[
        "Click More info, then Run anyway.",
        "Windows shows this for new apps without a paid certificate. It doesn't mean a virus was found.",
    ]),
    ("🤔", "Nothing happened in champ select", &[
        "Look at the main screen: it says why.",
        "Twitch has to be connected, and your channel needs Channel Points turned on.",
        "Check the game mode is on in Settings → Games, and predictions aren't paused.",
    ]),
    ("💸", "How do I refund a prediction?", &[
        "On the main screen, press and hold Hold to refund.",
        "Everyone gets their points back.",
    ]),
    ("🙈", "Nobody voted. Can it refund by itself?", &[
        "Yes. Settings → Question and answers → turn on Refund if chat is quiet.",
        "Nothing shows on stream when it does.",
    ]),
    ("⏸️", "How do I skip a game or pause?", &[
        "One game: click Next game, then Skip just the next game.",
        "Until you're back: press Pause on the main screen.",
    ]),
    ("💬", "How do I change the question or the time?", &[
        "Settings → Question and answers.",
    ]),
    ("🎨", "How do I change how the overlay looks?", &[
        "Settings → Overlay: pick a style, colors, font and icons.",
    ]),
    ("🔌", "It says Reconnect", &[
        "Click Reconnect and approve it on Twitch again.",
        "Twitch signs the app out if you don't open it for 30 days.",
    ]),
];

impl App {
    /// Help: short topics that open in place, and where to go if still stuck.
    fn help_page(&mut self, ui: &mut Ui, look: &Look) {
        const ROW: f32 = 60.0;
        let _words = theme::words_on(&[look.panel]);
        for (i, (emoji, question, steps)) in HELP.iter().enumerate() {
            let open = self.help_open == Some(i);
            egui::Frame::NONE
                .fill(look.panel)
                .stroke(egui::Stroke::new(2.0, look.pill_rim))
                .corner_radius(CornerRadius::same(18))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *question));
                    if resp.hovered() {
                        ui.painter().rect_filled(row, CornerRadius::same(18), theme::lerp_color(look.panel, TEXT, 0.05));
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    crate::emoji::paint_text(ui, emoji, pos2(row.left() + 32.0, row.center().y), 26.0, false);
                    let p = ui.painter().with_clip_rect(Rect::from_min_max(pos2(row.left() + 60.0, row.top()), pos2(row.right() - 44.0, row.bottom())));
                    theme::text(&p, pos2(row.left() + 60.0, row.center().y), Align2::LEFT_CENTER, question, bold(M), TEXT);
                    paint_icon(ui, if open { Icon::Minus } else { Icon::Plus }, pos2(row.right() - 24.0, row.center().y), 18.0, look.dim);
                    if resp.clicked() {
                        self.help_open = if open { None } else { Some(i) };
                    }
                    if open {
                        egui::Frame::NONE.inner_margin(egui::Margin { left: 60, right: 20, top: 0, bottom: 16 }).show(ui, |ui| {
                            for (n, step) in steps.iter().enumerate() {
                                let text = if steps.len() > 1 { format!("{}. {step}", n + 1) } else { (*step).to_string() };
                                para(ui, &text, ink_text());
                                ui.add_space(6.0);
                            }
                        });
                    }
                });
            ui.add_space(10.0);
        }
        ui.add_space(14.0);
        label_strong(ui, "Still stuck?");
        ui.add_space(6.0);
        para(ui, "Message me on X. Settings → About → Copy details first, and paste them in.", ink_faint());
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if pill(ui, "Report a bug", Some((Mark::Icon(Icon::ExternalLink), true)), Kind::Primary, true, false).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(BUG_REPORTS));
            }
            if pill(ui, "Full guide", Some((Mark::Icon(Icon::ExternalLink), true)), Kind::Quiet, true, false).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(GUIDE));
            }
        });
    }
}

const GUIDE: &str = "https://github.com/MythicDrop/lol-twitch-predictions#quick-start";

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

// ------------------------------------------------------ overlay pickers ---

/// The Overlay page's pinned sample, with its moment buttons under it.
const PREVIEW_H: f32 = 228.0;

/// From this wide, pages sit side by side: Settings' sidebar, Home's two columns.
const WIDE: f32 = 760.0;
/// The window's size when it opens, and the smallest it goes: wide enough
/// for Settings' sidebar, its pickers and the overlay preview side by side
/// (236 + 420 + 344), and tall enough for Home's card and controls unscrolled.
pub const START_SIZE: [f32; 2] = [1100.0, 760.0];
pub const MIN_SIZE: [f32; 2] = [1000.0, 720.0];
const SIDEBAR_W: f32 = 236.0;
/// A single page's column in a wide window, and Settings' page at most.
const COLUMN: f32 = 480.0;
/// Home's left column: the card at the size it has in a narrow window.
const HOME_W: f32 = 400.0;
const PAGE_W: f32 = 520.0;

/// One page in Settings' sidebar: its emoji and name, lit when open.
fn nav_row(ui: &mut Ui, section: Section, on: bool) -> Response {
    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, section.title()));
    let round = CornerRadius::same(12);
    if on {
        // A wash of the window's own colour, so the words read on every palette.
        ui.painter().rect_filled(row, round, wash(0.12));
        ui.painter().rect_stroke(row, round, egui::Stroke::new(1.0, wash(0.18)), egui::StrokeKind::Inside);
    } else if resp.hovered() {
        ui.painter().rect_filled(row, round, wash(0.06));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    crate::emoji::paint_text(ui, section.emoji(), pos2(row.left() + 22.0, row.center().y), 20.0, false);
    theme::text(ui.painter(), pos2(row.left() + 44.0, row.center().y), Align2::LEFT_CENTER, section.title(), bold(15.0), if on { ink_text() } else { ink_dim() });
    ui.add_space(2.0);
    resp
}

/// The overlay's styles, by kind.
const STYLES: [(&str, &[(theme::CardShape, &str)]); 3] = [
    ("Simple", &[(theme::CardShape::Dial, "Dial"), (theme::CardShape::Bar, "Bar")]),
    ("Playful", &[(theme::CardShape::Tug, "Tug of war"), (theme::CardShape::Keys, "Keycaps"), (theme::CardShape::Chat, "Chat bubbles")]),
    (
        "Broadcast",
        &[
            (theme::CardShape::Scorebug, "Scorebug"),
            (theme::CardShape::Tape, "Tale of the tape"),
            (theme::CardShape::Tower, "Timing tower"),
            (theme::CardShape::Tote, "Tote board"),
            (theme::CardShape::Odds, "Odds board"),
            (theme::CardShape::Momentum, "Momentum"),
        ],
    ),
];

const PALETTES: [(Palette, &str); 7] = [
    (Palette::Signature, "Style's own"),
    (Palette::Neutral, "Neutral"),
    (Palette::Pastel, "Pastel"),
    (Palette::Bubblegum, "Bubblegum"),
    (Palette::Monochrome, "Monochrome"),
    (Palette::Redline, "Redline"),
    (Palette::Navy, "Navy"),
];

const FONTS: [(Option<theme::Font>, &str); 7] = [
    (None, "Style's own"),
    (Some(theme::Font::Classic), "Classic"),
    (Some(theme::Font::Bubbly), "Bubbly"),
    (Some(theme::Font::Chunky), "Chunky"),
    (Some(theme::Font::Arcade), "Arcade"),
    (Some(theme::Font::Wide), "Wide"),
    (Some(theme::Font::Esports), "Esports"),
];

fn style_name(shape: theme::CardShape) -> &'static str {
    STYLES.iter().flat_map(|(_, s)| s.iter()).find(|(s, _)| *s == shape).map_or("Dial", |(_, n)| n)
}

fn palette_name(palette: Palette) -> &'static str {
    if palette == Palette::Custom {
        return "Custom";
    }
    PALETTES.iter().find(|(p, _)| *p == palette).map_or("Custom", |(_, n)| n)
}

/// A clickable picker tile of `size`.
fn pick_tile(ui: &mut Ui, size: Vec2, name: &str, on: bool) -> (Rect, Response) {
    let (cell, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
    if resp.hovered() && !on && ui.is_enabled() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (cell, resp)
}

/// A picker tile's edge: bright and thicker when it's the one picked.
fn tile_outline(p: &egui::Painter, cell: Rect, on: bool, look: &Look) {
    p.rect_stroke(cell, CornerRadius::same(18), egui::Stroke::new(if on { 3.0 } else { 2.0 }, if on { ink_text() } else { look.pill_rim }), egui::StrokeKind::Inside);
}

/// The biggest rect of width over height `aspect` centred in `room`.
fn fit(room: Rect, aspect: f32) -> Rect {
    let size = if room.width() / room.height() > aspect { vec2(room.height() * aspect, room.height()) } else { vec2(room.width(), room.width() / aspect) };
    Rect::from_center_size(room.center(), size)
}
