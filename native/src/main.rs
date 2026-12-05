//! Auto Predictions for League, as a native egui app built on fastframe
//! (https://fastframe.dev): one binary, no web view. The bot lives in
//! `core_bot`; this file starts it and draws the window.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod screens;
mod theme;
mod ticker;
mod update;

use core_bot::app::{self, Action, Changed, Core, Shared, Snapshot};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

fastframe_icons::icons! {
    /// Every icon the window draws: Lucide (ISC) outlines and the Twitch
    /// glyph from Simple Icons (CC0), white so egui can tint them.
    pub enum Icon {
        prefix: "autopredictions-icon-",
        directory: "../assets/icons/",
        ArrowLeft => "arrow-left",
        Ban => "ban",
        Check => "check",
        ChevronRight => "chevron-right",
        CircleAlert => "circle-alert",
        CircleCheck => "circle-check",
        Circle => "circle",
        Clock => "clock",
        Coins => "coins",
        Copy => "copy",
        Dices => "dices",
        ExternalLink => "external-link",
        Gamepad => "gamepad-2",
        Hourglass => "hourglass",
        Lock => "lock",
        Minus => "minus",
        Overlay => "picture-in-picture-2",
        Pause => "pause",
        Play => "play",
        Plus => "plus",
        Radio => "radio",
        Settings => "settings-2",
        Skull => "skull",
        Timer => "timer",
        Trophy => "trophy",
        Twitch => "twitch",
        Undo => "undo-2",
        X => "x",
    }
}

/// Shared between the bot's thread and the window.
#[derive(Clone)]
pub struct Bridge {
    pub shared: Shared,
    /// Set when the bot changed something; the window takes a new snapshot.
    pub dirty: Arc<AtomicBool>,
    /// A second launch asked this copy to come forward.
    pub show: Arc<AtomicBool>,
    pub ctx: Arc<Mutex<Option<egui::Context>>>,
    pub actions: tokio::sync::mpsc::UnboundedSender<Action>,
    pub updates: update::Updates,
}

impl Bridge {
    fn wake(&self) {
        if let Some(ctx) = self.ctx.lock().ok().and_then(|c| c.clone()) {
            ctx.request_repaint();
        }
    }
    pub fn send(&self, a: Action) {
        let _ = self.actions.send(a);
    }
    /// The latest state, when the bot isn't mid-tick.
    pub fn snapshot(&self) -> Option<Snapshot> {
        self.shared.try_lock().ok().map(|c| c.snapshot())
    }
}

fn main() -> eframe::Result {
    load_dlls_from_system32_only();
    // First of all: this process may be fastframe's update helper, which
    // installs and exits here. Otherwise the update flags come out.
    let launch = fastframe_update::intercept(&update::UPDATES);
    // The helper runs a download with --version before installing it.
    if launch.arguments.iter().any(|a| a == "--version") {
        println!("{} {}", update::SLUG, env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    app::yield_to_the_game();

    // Two copies would open two predictions per game: a second launch only
    // brings the first window forward.
    let show = Arc::new(AtomicBool::new(false));
    let ctx_slot: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));
    let slot = fastframe_instance::Slot::new(app::APP_ID);
    let _guard = {
        let show = show.clone();
        let ctx_slot = ctx_slot.clone();
        match slot.claim("show", move |request| match request {
            "show" => {
                show.store(true, Ordering::Relaxed);
                if let Some(ctx) = ctx_slot.lock().ok().and_then(|c| c.clone()) {
                    ctx.request_repaint();
                }
                Some("ok".to_owned())
            }
            _ => None,
        }) {
            fastframe_instance::Claim::First(guard) => guard,
            _ => return Ok(()),
        }
    };

    let dir = app::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    core_bot::log::init(&dir);
    core_bot::log!("[app] started version {}", env!("CARGO_PKG_VERSION"));
    let core = Core::load(dir);
    let updates = update::Updates::default();
    updates.set_enabled(core.bot.settings.auto_update);
    let shared: Shared = Arc::new(tokio::sync::Mutex::new(core));
    let dirty = Arc::new(AtomicBool::new(true));
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Action>();
    let bridge = Bridge { shared: shared.clone(), dirty: dirty.clone(), show, ctx: ctx_slot, actions: tx, updates };
    bridge.updates.start(bridge.ctx.clone());

    // The bot runs on its own small runtime; the window never waits on it.
    let changed: Changed = {
        let b = bridge.clone();
        Arc::new(move || {
            b.dirty.store(true, Ordering::Relaxed);
            b.wake();
        })
    };
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("start the bot's runtime");
    runtime.spawn(app::run(shared.clone(), changed.clone()));
    runtime.spawn(async move {
        while let Some(a) = rx.recv().await {
            let (shared, changed) = (shared.clone(), changed.clone());
            tokio::spawn(async move { app::perform(&shared, &changed, a).await });
        }
    });

    // Handed to the window once; a second renderer attempt starts plainly.
    let launch_state = Mutex::new(Some(launch));

    fastframe_titlebar::init();
    fastframe_titlebar::set_enabled(true);
    // Full hinting with linear coverage, picked by eye against the other
    // settings on a 100% (96 DPI) display. egui's dark theme otherwise
    // thickens glyph edges (2c - c²), which looks blocky on a dark ground.
    let text = fastframe_text::TextRendering {
        hinting: fastframe_text::Hinting::Full,
        coverage: fastframe_text::Coverage::Linear,
        ..fastframe_text::detect()
    };

    fastframe_graphics::Graphics::new("Auto Predictions").run_native(
        || eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title("Auto Predictions for League")
                .with_inner_size([420.0, 720.0])
                .with_min_inner_size([360.0, 520.0])
                .with_decorations(!fastframe_titlebar::enabled()),
            ..Default::default()
        },
        || {
            let bridge = bridge.clone();
            let start = screens::Start::take(&launch_state);
            Box::new(move |cc| {
                egui_extras::install_image_loaders(&cc.egui_ctx);
                install::<Icon>(&cc.egui_ctx);
                fastframe_titlebar::install(&cc.egui_ctx);
                let mut fonts = theme::fonts();
                text.apply_to(&mut fonts);
                cc.egui_ctx.set_fonts(fonts);
                theme::style(&cc.egui_ctx);
                cc.egui_ctx.all_styles_mut(|s| text.apply_to_visuals(&mut s.visuals));
                *bridge.ctx.lock().expect("ctx slot") = Some(cc.egui_ctx.clone());
                Ok(Box::new(screens::App::new(bridge, start)))
            })
        },
    )
}

/// DLLs loaded by name at runtime (OpenGL, theming, ...) come only from
/// System32, never from the folder the exe was unzipped to: a DLL planted in
/// Downloads can't ride along. Imports at load time are covered by
/// /DEPENDENTLOADFLAG in .cargo/config.toml.
/// https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-setdefaultdlldirectories
#[cfg(windows)]
fn load_dlls_from_system32_only() {
    use windows_sys::Win32::System::LibraryLoader::{SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32};
    // SAFETY: takes a flag and changes this process's DLL search path only.
    // A failure leaves Windows' default search order.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
}

#[cfg(not(windows))]
fn load_dlls_from_system32_only() {}

fn install<I: fastframe_icons::IconSet>(ctx: &egui::Context) {
    fastframe_icons::install::<I>(ctx);
}
