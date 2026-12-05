//! The notification-area icon (fastframe-tray), and the Windows notifications
//! for a prediction opening and ending (fastframe-notifications).

use fastframe_notifications as notifications;
use fastframe_tray::{Config, Event, MenuItem, Tray};

/// The app's picture: Windows' own crystal ball emoji, read from Segoe UI
/// Emoji on this PC. The window, the tray and the notifications all show it.
const LOGO: char = '\u{1F52E}';

/// The logo as square, straight-alpha RGBA, `size` on each side. Blank if
/// this PC has no Segoe UI Emoji.
pub fn logo_rgba(size: usize) -> Vec<u8> {
    crate::theme::system_font("seguiemj.ttf").and_then(|font| draw_glyph(font, LOGO, size)).unwrap_or_else(|| vec![0; size * size * 4])
}

/// One colour glyph of `font`, as large as fits a `size` square, centred.
/// Drawn the way egui's epaint draws colour emoji (vello_cpu over the
/// font's COLR layers; epaint 0.37 `font_face.rs`, `rasterize_color_glyph`).
fn draw_glyph(font: Vec<u8>, c: char, size: usize) -> Option<Vec<u8>> {
    use skrifa::MetadataProvider;
    use vello_cpu::{color, peniko};
    let id = skrifa::FontRef::new(&font).ok()?.charmap().map(c)?.to_u32();
    let blob = peniko::FontData::new(peniko::Blob::new(std::sync::Arc::new(font)), 0);
    // Paints the glyph at `em` with its pen at `at` on a `canvas` square;
    // returns the premultiplied pixels and the painted box.
    let paint = |em: f32, at: (f32, f32), canvas: u16| {
        let mut ctx = vello_cpu::RenderContext::new(canvas, canvas);
        let mut resources = vello_cpu::Resources::new();
        ctx.set_paint(color::OpaqueColor::<color::Srgb>::WHITE);
        ctx.glyph_run(&mut resources, &blob).font_size(em).hint(false).fill_glyphs(std::iter::once(vello_cpu::Glyph { id, x: at.0, y: at.1 }));
        let mut pixmap = vello_cpu::Pixmap::new(canvas, canvas);
        ctx.render(&mut pixmap, &mut resources);
        let px = pixmap.data_as_u8_slice().to_vec();
        let n = canvas as usize;
        let (mut lo, mut hi) = ([n, n], [0, 0]);
        for y in 0..n {
            for x in 0..n {
                if px[4 * (y * n + x) + 3] != 0 {
                    lo = [lo[0].min(x), lo[1].min(y)];
                    hi = [hi[0].max(x + 1), hi[1].max(y + 1)];
                }
            }
        }
        (px, lo, hi)
    };
    // First at one em, to measure; then again scaled to fill the square.
    let em = size as f32;
    let canvas = (3 * size).min(u16::MAX as usize) as u16;
    let (_, lo, hi) = paint(em, (em, 2.0 * em), canvas);
    let (w, h) = (hi[0].checked_sub(lo[0])?, hi[1].checked_sub(lo[1])?);
    if w == 0 || h == 0 {
        return None;
    }
    let k = size as f32 / w.max(h) as f32;
    // Put the measured box's centre at the canvas centre.
    let mid = canvas as f32 / 2.0;
    let pen = (mid - ((lo[0] + hi[0]) as f32 / 2.0 - em) * k, mid - ((lo[1] + hi[1]) as f32 / 2.0 - 2.0 * em) * k);
    let (px, ..) = paint(em * k, pen, canvas);
    // Cut the centred square out, straight alpha.
    let n = canvas as usize;
    let off = (n - size) / 2;
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let i = 4 * ((y + off) * n + x + off);
            let c = egui::Color32::from_rgba_premultiplied(px[i], px[i + 1], px[i + 2], px[i + 3]);
            out.extend_from_slice(&c.to_srgba_unmultiplied());
        }
    }
    Some(out)
}

/// The logo as the window's and taskbar's icon, drawn once: the overlay
/// hands it over every frame.
pub fn window_icon() -> std::sync::Arc<egui::IconData> {
    const SIZE: usize = 256;
    static ICON: std::sync::OnceLock<std::sync::Arc<egui::IconData>> = std::sync::OnceLock::new();
    ICON.get_or_init(|| std::sync::Arc::new(egui::IconData { rgba: logo_rgba(SIZE), width: SIZE as u32, height: SIZE as u32 })).clone()
}

/// The logo as a PNG, for the notifications' app icon.
fn logo_png() -> Vec<u8> {
    const SIZE: usize = 256;
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, SIZE as u32, SIZE as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let written = enc.write_header().and_then(|mut w| w.write_image_data(&logo_rgba(SIZE)));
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
            icon: logo_rgba,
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
    // A saturated colour from the app's palette, behind the logo (see the crate's README).
    let app = notifications::App::new(app_id, "Mythic Guess").logo(&logo_png(), [0x3b, 0x82, 0xf6]);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logo_draws() {
        // It comes from Windows' emoji font; a PC (or build server) without it gets a blank icon.
        if crate::theme::system_font("seguiemj.ttf").is_none() {
            return;
        }
        let icon = window_icon();
        assert_eq!((icon.width, icon.height), (256, 256));
        // Not the blank fallback: some pixels are opaque.
        assert!(icon.rgba.chunks(4).any(|p| p[3] == 255));
        assert!(logo_png().starts_with(b"\x89PNG"));
    }
}
