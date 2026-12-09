//! The notification-area icon (fastframe-tray), and the Windows notifications
//! for a prediction opening and ending (fastframe-notifications).

use fastframe_notifications as notifications;
use fastframe_tray::{Config, Event, MenuItem, Tray};

/// The app's picture, a crystal ball with stars (assets/logo.png, 256 px,
/// made with Recraft V4.1 on Higgsfield). The exe carries the same picture
/// as assets/app.ico (build.rs). The window, the tray and the notifications
/// all show it.
const LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");

/// The logo as square, straight-alpha RGBA, `size` on each side.
pub fn logo_rgba(size: usize) -> Vec<u8> {
    static LOGO: std::sync::OnceLock<(usize, Vec<u8>)> = std::sync::OnceLock::new();
    let (side, px) = LOGO.get_or_init(|| decode(LOGO_PNG).unwrap_or((1, vec![0; 4])));
    shrink(px, *side, size)
}

/// A square 8-bit RGBA PNG's side and pixels.
fn decode(png_bytes: &[u8]) -> Option<(usize, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut px = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut px).ok()?;
    if info.color_type != png::ColorType::Rgba || info.width != info.height {
        return None;
    }
    px.truncate(info.buffer_size());
    Some((info.width as usize, px))
}

/// `px` (a `side` square) scaled to a `size` square: each output pixel is
/// the average of the source pixels it covers, weighted by alpha so the
/// see-through background does not darken the edges.
fn shrink(px: &[u8], side: usize, size: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(size * size * 4);
    for oy in 0..size {
        let (y0, y1) = (oy * side / size, ((oy + 1) * side).div_ceil(size).max(oy * side / size + 1));
        for ox in 0..size {
            let (x0, x1) = (ox * side / size, ((ox + 1) * side).div_ceil(size).max(ox * side / size + 1));
            let mut sum = [0u64; 4];
            for y in y0..y1.min(side) {
                for x in x0..x1.min(side) {
                    let p = &px[4 * (y * side + x)..][..4];
                    let a = u64::from(p[3]);
                    sum[0] += u64::from(p[0]) * a;
                    sum[1] += u64::from(p[1]) * a;
                    sum[2] += u64::from(p[2]) * a;
                    sum[3] += a;
                }
            }
            let n = ((y1.min(side) - y0) * (x1.min(side) - x0)) as u64;
            // A fully clear patch stays clear black.
            let mean = |c: u64| c.checked_div(sum[3]).unwrap_or(0) as u8;
            out.extend_from_slice(&[mean(sum[0]), mean(sum[1]), mean(sum[2]), (sum[3] / n) as u8]);
        }
    }
    out
}

/// The logo as the window's and taskbar's icon, drawn once: the overlay
/// hands it over every frame.
pub fn window_icon() -> std::sync::Arc<egui::IconData> {
    const SIZE: usize = 256;
    static ICON: std::sync::OnceLock<std::sync::Arc<egui::IconData>> = std::sync::OnceLock::new();
    ICON.get_or_init(|| std::sync::Arc::new(egui::IconData { rgba: logo_rgba(SIZE), width: SIZE as u32, height: SIZE as u32 })).clone()
}

/// The logo on the taskbar. egui hands winit only the title bar's icon
/// (egui-winit `set_window_icon`, which winit sets as ICON_SMALL in
/// platform_impl/windows/window.rs); the taskbar shows ICON_BIG, so it was
/// blank. The same WM_SETICON winit's `set_taskbar_icon` sends.
#[cfg(windows)]
pub fn set_taskbar_icon(window: &impl raw_window_handle::HasWindowHandle) {
    use raw_window_handle::RawWindowHandle;
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIcon, SendMessageW, ICON_BIG, WM_SETICON};
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    let icon = window_icon();
    // Windows wants BGRA, and a mask that is the alpha inverted, as winit's
    // own icons (platform_impl/windows/icon.rs).
    let mut bgra = icon.rgba.clone();
    let mut mask = Vec::with_capacity(bgra.len() / 4);
    for px in bgra.as_chunks_mut::<4>().0 {
        mask.push(px[3].wrapping_sub(u8::MAX));
        px.swap(0, 2);
    }
    // SAFETY: both buffers hold width × height pixels and outlive the call;
    // the icon handle is then owned by the window for the process's life.
    unsafe {
        let hicon = CreateIcon(std::ptr::null_mut(), icon.width as i32, icon.height as i32, 1, 32, mask.as_ptr(), bgra.as_ptr());
        if !hicon.is_null() {
            SendMessageW(handle.hwnd.get() as _, WM_SETICON, ICON_BIG as usize, hicon as isize);
        }
    }
}

#[cfg(not(windows))]
pub fn set_taskbar_icon(_window: &impl raw_window_handle::HasWindowHandle) {}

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
        let icon = window_icon();
        assert_eq!((icon.width, icon.height), (256, 256));
        // Not the blank fallback: some pixels are opaque, the corners are clear.
        assert!(icon.rgba.chunks(4).any(|p| p[3] == 255));
        assert_eq!(icon.rgba[3], 0);
        assert!(logo_png().starts_with(b"\x89PNG"));
        // The tray's small sizes.
        for size in [16, 20, 24, 32] {
            let small = logo_rgba(size);
            assert_eq!(small.len(), size * size * 4);
            assert!(small.chunks(4).any(|p| p[3] > 200));
        }
    }
}
