//! The notification-area icon (fastframe-tray), and the Windows notifications
//! for a prediction opening and ending (fastframe-notifications).

use fastframe_notifications as notifications;
use fastframe_tray::{Config, Event, MenuItem, Tray};

/// The tray's and the notifications' picture: Twemoji's trophy.
const TROPHY: &[u8] = include_bytes!("../assets/emoji/trophy.svg");

/// The trophy as square, straight-alpha RGBA, `size` on each side.
fn trophy_rgba(size: usize) -> Vec<u8> {
    let hint = egui::SizeHint::Size { width: size as u32, height: size as u32, maintain_aspect_ratio: true };
    match egui_extras::image::load_svg_bytes_with_size(TROPHY, hint, &Default::default()) {
        Ok(img) if img.size == [size, size] => img.pixels.iter().flat_map(|p| p.to_srgba_unmultiplied()).collect(),
        _ => vec![0; size * size * 4],
    }
}

/// The trophy as a PNG, for the notifications' app icon.
fn trophy_png() -> Vec<u8> {
    const SIZE: usize = 256;
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, SIZE as u32, SIZE as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let written = enc.write_header().and_then(|mut w| w.write_image_data(&trophy_rgba(SIZE)));
    if written.is_err() {
        out.clear();
    }
    out
}

/// What the tray asked the window to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Show,
    Quit,
}

/// The tray icon, with Show and Quit. `None` when Windows gave no tray.
pub fn spawn(wake: impl Fn() + Send + Sync + 'static) -> Option<Tray> {
    Tray::spawn(
        Config {
            id: "mythic-guess",
            title: "Mythic Guess".into(),
            icon: trophy_rgba,
            template_icon: None,
            themed_icon: false,
            menu: vec![MenuItem::action("show", "Show Mythic Guess"), MenuItem::Separator, MenuItem::action("quit", "Quit")],
        },
        wake,
    )
}

/// The tray's clicks since the last frame, as one request.
pub fn asks(tray: &Tray) -> Option<Ask> {
    let mut ask = None;
    for event in tray.events() {
        match event {
            Event::Show | Event::Toggle | Event::Menu("show") => ask = ask.or(Some(Ask::Show)),
            Event::Menu("quit") => ask = Some(Ask::Quit),
            Event::Menu(_) => {}
        }
    }
    ask
}

/// The notifications client, under the app's own Windows identity.
pub fn notifier(app_id: &str) -> Option<notifications::Client> {
    // A saturated colour from the app's palette, behind the trophy (see the crate's README).
    let app = notifications::App::new(app_id, "Mythic Guess").logo(&trophy_png(), [0x3b, 0x82, 0xf6]);
    match notifications::Client::new(app) {
        Ok(c) => Some(c),
        Err(e) => {
            core_bot::log!("[app] notifications unavailable: {e}");
            None
        }
    }
}

/// Shows one notification, replacing the last (same key), with no sound.
pub fn notify(client: &notifications::Client, title: &str, body: &str) {
    let n = notifications::Notification::new(title).body(body).key("prediction").sound(notifications::Sound::Silent);
    if let Err(e) = client.show(n) {
        core_bot::log!("[app] notification not shown: {e}");
    }
}
