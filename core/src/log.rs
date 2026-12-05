//! The app's log: `log.txt` in the data folder, for bug reports. A window
//! app has no console, so without this every message was lost.
//!
//! Lines never carry tokens or passwords (TCASVS V3.2.3): only phases,
//! counts and error messages. The file is opened per line, so nothing holds
//! it open and Remove all my data can delete the folder.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub const FILE: &str = "log.txt";
const OLD: &str = "log.old.txt";
/// Past this, the log moves to `log.old.txt` at the next start.
const MAX_BYTES: u64 = 512 * 1024;

static PATH: OnceLock<PathBuf> = OnceLock::new();
/// Keeps lines from two threads from interleaving.
static WRITE: Mutex<()> = Mutex::new(());

/// Starts logging to `dir/log.txt`, keeping one older file.
pub fn init(dir: &Path) {
    let path = dir.join(FILE);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(&path, dir.join(OLD));
    }
    let _ = PATH.set(path);
}

/// Writes one line, stamped with UTC time. Use the `log!` macro.
pub fn line(args: std::fmt::Arguments) {
    let text = format!("{} {args}", stamp(crate::app::now()));
    eprintln!("{text}");
    let Some(path) = PATH.get() else { return };
    let _guard = WRITE.lock();
    // No create_dir: once the folder is removed, logging stops.
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{text}");
    }
}

/// The last `n` lines of the log, for Copy details.
pub fn tail(n: usize) -> String {
    let Some(text) = PATH.get().and_then(|p| std::fs::read_to_string(p).ok()) else { return String::new() };
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// `2026-12-05 14:03:12Z` from Unix seconds (Hinnant's civil-from-days).
fn stamp(secs: f64) -> String {
    let secs = secs as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => { $crate::log::line(format_args!($($arg)*)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_are_utc_dates() {
        assert_eq!(stamp(0.0), "1970-01-01 00:00:00Z");
        assert_eq!(stamp(951_782_400.0), "2000-02-29 00:00:00Z");
        assert_eq!(stamp(1_796_479_392.0), "2026-12-05 14:03:12Z");
    }
}
