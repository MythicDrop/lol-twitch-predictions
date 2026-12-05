//! Primary LCU credential discovery: read the running `LeagueClientUx.exe`
//! command line.
//!
//! This is install-location-independent. The lockfile path varies by install
//! (default `C:\Riot Games\...`, but Garena, secondary drives, and custom
//! folders all differ), whereas the process always launches with
//! `--app-port=<port>` and `--remoting-auth-token=<password>` — the exact LCU
//! credentials we need. Mature LCU libraries treat this as the primary source
//! and the lockfile as the fallback; we do the same.

use super::Credentials;
use sysinfo::{ProcessRefreshKind, RefreshKind, System, UpdateKind};

/// Scan running processes for `LeagueClientUx.exe` and pull the LCU port +
/// auth token from its argv. Returns `None` if the client isn't running or the
/// expected args are absent.
///
/// Blocking (full process-table walk) — call from `spawn_blocking` in async
/// contexts so the 3s poll doesn't stall a tokio worker.
pub fn discover() -> Option<Credentials> {
    // Refresh ONLY the process list with command lines — `new_all()` would also
    // walk memory/CPU/disks/networks every 3s poll for nothing.
    let sys = System::new_with_specifics(
        RefreshKind::nothing()
            .with_processes(ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always)),
    );

    for proc in sys.processes().values() {
        if !proc.name().to_string_lossy().contains("LeagueClientUx") {
            continue;
        }

        let mut port: Option<u16> = None;
        let mut password: Option<String> = None;

        for arg in proc.cmd() {
            // `to_string_lossy()` yields a Cow<str>; method calls auto-deref to
            // str, so strip_prefix works directly.
            let arg = arg.to_string_lossy();
            if let Some(v) = arg.strip_prefix("--app-port=") {
                port = v.parse().ok();
            } else if let Some(v) = arg.strip_prefix("--remoting-auth-token=") {
                password = Some(v.to_string());
            }
        }

        if let (Some(port), Some(password)) = (port, password) {
            return Some(Credentials { port, password });
        }
    }
    None
}
