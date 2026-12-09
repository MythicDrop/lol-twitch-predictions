//! The stream overlay, in a process of its own.
//!
//! OBS's Game Capture hooks one OpenGL window per process: the first one to
//! swap after capture starts (`gl_capture` in obs-studio's
//! plugins/win-capture/graphics-hook/gl-capture.c checks only
//! `hdc == data.hdc`, set by whichever window ran `gl_init` first). With the
//! overlay drawn by the main process, picking "Prediction overlay" in OBS
//! could capture the whole app instead. Here the overlay is a second copy of
//! this same exe, started with `--overlay`, with only the one window.
//!
//! The main app writes what the card shows to the copy's stdin, one JSON
//! line per change. The copy only draws: it opens no predictions and talks
//! to nothing else. When the main app goes, the pipe closes and the copy
//! quits; when the overlay window is closed, the main app sees its stdout
//! close and turns the overlay off.

use crate::board::{self, Board, Phase, Scoreboard};
use crate::theme::{self, body, Look, TEXT};
use core_bot::store::{Colors, Icons};
use egui::{Color32, CornerRadius, Key};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

/// The argument that starts the overlay copy.
pub const FLAG: &str = "--overlay";

/// Everything the overlay card needs, sent on each change.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Feed {
    pub board: Option<Board>,
    pub colors: Colors,
    pub icons: Icons,
    /// Hide during the game, and how long the result stays up.
    pub hide: bool,
    pub hold_secs: u32,
}

// ------------------------------------------------------- the main app ---

/// The running overlay copy, from the main app's side. Dropping it closes
/// the copy.
pub struct Host {
    child: Child,
    lines: Option<mpsc::Sender<String>>,
    closed: Arc<AtomicBool>,
    last: Option<Feed>,
}

impl Host {
    /// Starts this same exe, by its own full path, as the overlay.
    pub fn start(wake: Arc<Mutex<Option<egui::Context>>>) -> std::io::Result<Self> {
        let exe = std::env::current_exe()?;
        let mut child = Command::new(exe)
            .arg(FLAG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut stdin = child.stdin.take().expect("piped stdin");
        let mut stdout = child.stdout.take().expect("piped stdout");
        // Writes off the window's thread, so a busy copy never stalls it.
        let (lines, rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            for line in rx {
                if stdin.write_all(line.as_bytes()).and_then(|()| stdin.flush()).is_err() {
                    break;
                }
            }
        });
        // The copy never writes: its stdout closes when it exits.
        let closed = Arc::new(AtomicBool::new(false));
        {
            let closed = closed.clone();
            std::thread::spawn(move || {
                let mut sink = [0u8; 64];
                while matches!(stdout.read(&mut sink), Ok(n) if n > 0) {}
                closed.store(true, Ordering::Relaxed);
                if let Some(ctx) = wake.lock().ok().and_then(|c| c.clone()) {
                    ctx.request_repaint();
                }
            });
        }
        Ok(Self { child, lines: Some(lines), closed, last: None })
    }

    /// Sends the card, when it changed.
    pub fn send(&mut self, feed: Feed) {
        if self.last.as_ref() == Some(&feed) {
            return;
        }
        if let (Some(lines), Ok(mut line)) = (&self.lines, serde_json::to_string(&feed)) {
            line.push('\n');
            let _ = lines.send(line);
        }
        self.last = Some(feed);
    }

    /// The overlay window was closed.
    pub fn closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.lines = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ------------------------------------------------------ the overlay copy ---

/// Runs the overlay copy until its window closes or the main app goes.
pub fn run() -> eframe::Result {
    let latest: Arc<Mutex<Option<Feed>>> = Arc::new(Mutex::new(None));
    let ctx_slot: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));
    {
        let (latest, ctx_slot) = (latest.clone(), ctx_slot.clone());
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if let Ok(feed) = serde_json::from_str::<Feed>(&line) {
                    *latest.lock().expect("feed") = Some(feed);
                    if let Some(ctx) = ctx_slot.lock().ok().and_then(|c| c.clone()) {
                        ctx.request_repaint();
                    }
                }
            }
            // The main app closed the pipe or quit: so does the overlay.
            std::process::exit(0);
        });
    }
    let text = fastframe_text::TextRendering {
        hinting: fastframe_text::Hinting::Full,
        coverage: fastframe_text::Coverage::Linear,
        ..fastframe_text::detect()
    };
    let start_shape = Look::of(&Colors::default()).shape;
    fastframe_graphics::Graphics::new("Prediction overlay").run_native(
        || eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title("Prediction overlay")
                .with_icon(crate::tray::window_icon())
                // See-through around the card, for OBS's Game Capture with
                // Allow Transparency.
                .with_transparent(true)
                .with_inner_size(board::natural_size(start_shape))
                .with_min_inner_size([160.0, 60.0]),
            ..Default::default()
        },
        || {
            let (latest, ctx_slot) = (latest.clone(), ctx_slot.clone());
            Box::new(move |cc| {
                egui_extras::install_image_loaders(&cc.egui_ctx);
                crate::install::<crate::Icon>(&cc.egui_ctx);
                let mut fonts = theme::fonts();
                text.apply_to(&mut fonts);
                cc.egui_ctx.set_fonts(fonts);
                theme::style(&cc.egui_ctx);
                cc.egui_ctx.all_styles_mut(|s| text.apply_to_visuals(&mut s.visuals));
                *ctx_slot.lock().expect("ctx slot") = Some(cc.egui_ctx.clone());
                crate::tray::set_taskbar_icon(cc);
                Ok(Box::new(Overlay {
                    latest,
                    board: Scoreboard::default(),
                    presence: board::Presence::default(),
                    shape: start_shape,
                    chroma: false,
                }))
            })
        },
    )
}

struct Overlay {
    latest: Arc<Mutex<Option<Feed>>>,
    board: Scoreboard,
    /// The card coming and going, when it hides during the game.
    presence: board::Presence,
    /// The shape the window was last sized for.
    shape: theme::CardShape,
    /// G switches a green background on, for chroma key.
    chroma: bool,
}

impl eframe::App for Overlay {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let feed = self.latest.lock().expect("feed").clone();
        let look = feed.as_ref().map_or_else(|| Look::of(&Colors::default()), |f| Look::of(&f.colors));
        if look.shape != self.shape {
            self.shape = look.shape;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(board::natural_size(look.shape)));
        }
        if ui.input(|i| i.key_pressed(Key::G)) {
            self.chroma = !self.chroma;
        }
        let b = feed.as_ref().and_then(|f| f.board.clone());
        if b.as_ref().is_some_and(|b| matches!(b.phase, Phase::Open { .. })) {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        let fill = if self.chroma { Color32::from_rgb(0, 255, 0) } else { Color32::TRANSPARENT };
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(fill)).show(ui, |ui| {
            // Nothing for chat to predict on: nothing on stream. While the
            // window is the one selected (just opened, or clicked), a note
            // says why it's empty; it goes when you click away.
            if b.is_none() && ui.input(|i| i.viewport().focused.unwrap_or(false)) {
                let r = ui.max_rect().shrink(6.0);
                ui.painter().rect_filled(r, CornerRadius::same(12), Color32::from_black_alpha(215));
                let note = "Prediction overlay\nEmpty until a prediction opens. Add this window to OBS; this note hides when you click away.";
                let galley = ui.painter().layout(note.into(), body(13.0), TEXT, r.width() - 20.0);
                let at = r.center() - galley.size() / 2.0;
                ui.painter().galley(at, galley, TEXT);
            }
            if let (Some(b), Some(feed)) = (&b, &feed) {
                let rect = ui.max_rect();
                // Hidden during the game, if the streamer wants: still
                // drawn, unseen, so the result's wipe plays on its return.
                let now = ui.input(|i| i.time);
                let reveal = self.presence.update(&b.phase, now, feed.hide, f64::from(feed.hold_secs));
                if reveal.moving() {
                    ui.ctx().request_repaint();
                } else if let Some(next) = reveal.next {
                    ui.ctx().request_repaint_after(Duration::from_secs_f64(next));
                }
                self.board.show_coming(ui, rect, b, &look, &feed.icons, Some(reveal));
            }
        });
    }
}
