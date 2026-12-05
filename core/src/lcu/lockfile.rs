//! LCU lockfile discovery + parsing — the *fallback* credential source.
//!
//! When the League client is running it writes a `lockfile` containing the
//! credentials needed to talk to its local API (the "LCU" — League Client
//! Update API). The file is plain text, single line, colon-delimited:
//!
//! ```text
//! LeagueClient:23576:50321:5OQ_HnBVeImpZ-abcdef:https
//! └─ name    │ pid  │ port │ password (auth)     │ protocol
//! ```
//!
//! Crucially the lockfile lives in the **install directory** (default
//! `C:\Riot Games\League of Legends\lockfile`), NOT under `%LOCALAPPDATA%`.
//! Because the install path varies, [`super::process`] (reading the client's
//! command line) is the primary source; this module is the fallback that scans
//! a list of common install roots.

use std::path::PathBuf;

use super::Credentials;

/// Parsed contents of the LCU lockfile. Only `port`/`password` feed the LCU
/// connection; the rest is kept for logging/debugging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lockfile {
    pub process_name: String,
    pub pid: u32,
    pub port: u16,
    pub password: String,
    pub protocol: String,
}

/// Try each known install root in turn; return credentials from the first
/// readable, well-formed lockfile whose recorded PID is still alive. An
/// unclean League exit leaves the lockfile behind; trusting it would make the
/// monitor flap between "detected" and "connection lost" forever.
pub fn discover() -> Option<Credentials> {
    for path in known_paths() {
        if let Some(lf) = read(&path) {
            if !pid_alive(lf.pid) {
                continue; // stale lockfile from an unclean exit
            }
            return Some(Credentials {
                port: lf.port,
                password: lf.password,
            });
        }
    }
    None
}

/// Whether a process with this PID currently exists. (We don't check the
/// process *name*: PID reuse within the 3s poll window is vanishingly unlikely,
/// and a wrong-but-alive PID still fails closed at the TLS/auth handshake.)
fn pid_alive(pid: u32) -> bool {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[Pid::from_u32(pid)]),
        false,
        ProcessRefreshKind::nothing(),
    ) > 0
}

/// Common locations the League install (and therefore the lockfile) lands in.
/// Ordered most- to least-likely. `%LOCALAPPDATA%` is kept last only because an
/// older note claimed it lived there — it normally does not, but it's cheap to
/// check.
fn known_paths() -> Vec<PathBuf> {
    let mut paths = vec![
        PathBuf::from(r"C:\Riot Games\League of Legends\lockfile"),
        PathBuf::from(r"C:\Program Files\Riot Games\League of Legends\lockfile"),
        PathBuf::from(r"C:\Program Files (x86)\Riot Games\League of Legends\lockfile"),
    ];
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let mut p = PathBuf::from(local);
        p.push("Riot Games");
        p.push("League of Legends");
        p.push("lockfile");
        paths.push(p);
    }
    paths
}

/// Read + parse the lockfile at `path`. `None` if absent (client not running
/// or installed elsewhere) or malformed — both mean "no usable creds here."
fn read(path: &PathBuf) -> Option<Lockfile> {
    let contents = std::fs::read_to_string(path).ok()?;
    parse(&contents)
}

/// Parse the colon-delimited lockfile body into exactly 5 fields.
fn parse(raw: &str) -> Option<Lockfile> {
    let line = raw.trim();
    // `splitn(5, ':')` caps the split at 5 pieces. The password never contains
    // a colon in practice; capping is defensive so a stray colon would land
    // inside the password rather than create a 6th field we'd reject.
    let parts: Vec<&str> = line.splitn(5, ':').collect();
    if parts.len() != 5 {
        return None;
    }
    Some(Lockfile {
        process_name: parts[0].to_string(),
        pid: parts[1].parse().ok()?,
        port: parts[2].parse().ok()?,
        password: parts[3].to_string(),
        protocol: parts[4].to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_well_formed_lockfile() {
        let lf = parse("LeagueClient:23576:50321:5OQ_HnBVeImpZ:https").unwrap();
        assert_eq!(lf.process_name, "LeagueClient");
        assert_eq!(lf.pid, 23576);
        assert_eq!(lf.port, 50321);
        assert_eq!(lf.password, "5OQ_HnBVeImpZ");
        assert_eq!(lf.protocol, "https");
    }

    #[test]
    fn trims_trailing_newline() {
        assert!(parse("LeagueClient:1:2:pw:https\n").is_some());
    }

    #[test]
    fn rejects_truncated_lockfile() {
        assert!(parse("LeagueClient:23576:50321").is_none());
    }
}
