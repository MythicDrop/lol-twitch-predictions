//! Mythic Guess (auto predictions for League), as a native egui app built on fastframe
//! (https://fastframe.dev): one binary, no web view. The bot lives in
//! `core_bot`; this file starts it and draws the window.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod board;
#[cfg(test)]
mod concepts;
mod emoji;
mod overlay;
mod screens;
mod theme;
mod tray;
mod update;
mod when;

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
        Check => "check",
        ChevronRight => "chevron-right",
        Copy => "copy",
        ExternalLink => "external-link",
        Hourglass => "hourglass",
        Minus => "minus",
        Plus => "plus",
        Twitch => "twitch",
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
    // The stream overlay's own process (overlay.rs): only its window, and
    // none of the one-copy check, the bot or the updater.
    if std::env::args().skip(1).any(|a| a == overlay::FLAG) {
        return overlay::run();
    }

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
    let bridge = Bridge { shared: shared.clone(), dirty: dirty.clone(), show, ctx: ctx_slot, actions: tx, updates,
    };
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

    fastframe_graphics::Graphics::new("Mythic Guess").run_native(
        || eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title("Mythic Guess")
                .with_icon(tray::window_icon())
                // Wide, for Settings' sidebar and Home's two columns; never
                // smaller than they fit in (screens::MIN_SIZE).
                .with_inner_size(screens::START_SIZE)
                .with_min_inner_size(screens::MIN_SIZE)
                .with_decorations(!fastframe_titlebar::enabled())
                // Kept from when the stream overlay was a second window of
                // this process (it is its own process now, overlay.rs): the
                // main window paints its own background everywhere.
                .with_transparent(true),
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
                tray::set_taskbar_icon(cc);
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
    use windows_sys::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
    };
    // SAFETY: takes a flag and changes this process's DLL search path only.
    // A failure leaves Windows' default search order.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
}

#[cfg(not(windows))]
fn load_dlls_from_system32_only() {}

fn install<I: fastframe_icons::IconSet>(ctx: &egui::Context) {
    fastframe_icons::install::<I>(ctx);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Settings window on the Overlay page, from a throwaway data
    /// folder (never the streamer's), to look at: cargo test --release
    /// overlay_page -- --ignored. PREVIEW_SETTINGS is settings.json text.
    #[test]
    #[ignore]
    fn overlay_page() {
        let dir = std::env::temp_dir().join(format!("mg-overlay-page-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let settings =
            std::env::var("PREVIEW_SETTINGS").unwrap_or_else(|_| r#"{"onboarded":true}"#.into());
        std::fs::write(dir.join("settings.json"), settings).expect("settings");
        let shared: Shared = Arc::new(tokio::sync::Mutex::new(Core::load(dir)));
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel::<Action>();
        let ctx_slot: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));
        let bridge = Bridge {
            shared,
            dirty: Arc::new(AtomicBool::new(true)),
            show: Arc::new(AtomicBool::new(false)),
            ctx: ctx_slot,
            actions: tx,
            updates: update::Updates::default(),
        };
        // PREVIEW_OUT=path.png saves the window once it has settled, then closes it;
        // PREVIEW_HEIGHT makes it tall enough to see the whole page.
        let out = std::env::var("PREVIEW_OUT").ok();
        let height: f32 = std::env::var("PREVIEW_HEIGHT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(720.0);
        let width: f32 = std::env::var("PREVIEW_WIDTH")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(screens::START_SIZE[0]);
        // PREVIEW_PAGE=home or about opens there instead.
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title("MG overlay page")
                .with_inner_size([width, height]),
            event_loop_builder: Some(Box::new(|e| {
                use winit::platform::windows::EventLoopBuilderExtWindows;
                e.with_any_thread(true);
            })),
            ..Default::default()
        };
        eframe::run_native(
            "MG overlay page",
            options,
            Box::new(move |cc| {
                egui_extras::install_image_loaders(&cc.egui_ctx);
                install::<Icon>(&cc.egui_ctx);
                cc.egui_ctx.set_fonts(theme::fonts());
                theme::style(&cc.egui_ctx);
                *bridge.ctx.lock().expect("ctx slot") = Some(cc.egui_ctx.clone());
                let start = screens::Start::take(&Mutex::new(None));
                let app = screens::App::new(bridge, start);
                let app = match std::env::var("PREVIEW_PAGE").as_deref() {
                    Ok("home") => app,
                    Ok("home-overlay") => app.with_overlay_open(),
                    Ok("about") => app.on_about_page(),
                    _ => app.on_overlay_page(),
                };
                Ok(Box::new(Shot {
                    app,
                    out,
                    frames: 0,
                }))
            }),
        )
        .expect("window");
    }

    struct Shot {
        app: screens::App,
        out: Option<String>,
        frames: u32,
    }

    impl eframe::App for Shot {
        fn clear_color(&self, v: &egui::Visuals) -> [f32; 4] {
            self.app.clear_color(v)
        }
        fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
            self.app.logic(ctx, frame);
        }
        fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
            self.app.ui(ui, frame);
            let Some(out) = self.out.clone() else { return };
            let ctx = ui.ctx().clone();
            self.frames += 1;
            ctx.request_repaint();
            if self.frames == 120 {
                ctx.request_screenshot(move |img| {
                    let file = std::fs::File::create(&out).expect("create png");
                    let mut enc = png::Encoder::new(
                        std::io::BufWriter::new(file),
                        img.size[0] as u32,
                        img.size[1] as u32,
                    );
                    enc.set_color(png::ColorType::Rgba);
                    enc.set_depth(png::BitDepth::Eight);
                    let data: Vec<u8> = img
                        .pixels
                        .iter()
                        .flat_map(|c| c.to_srgba_unmultiplied())
                        .collect();
                    enc.write_header().unwrap().write_image_data(&data).unwrap();
                });
            }
            // The app hides to the tray on close, so the test ends the process.
            if self.frames == 140 {
                std::process::exit(0);
            }
        }
    }
}
