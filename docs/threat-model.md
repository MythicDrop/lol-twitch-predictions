# Threat model

What Auto Predictions for League protects, from whom, and where the edges
are. It answers TCASVS 5.0 V1.1, V1.3 and V1.4 (see
[security-checklist.md](security-checklist.md)). Update it when the app
gains a new connection, file, port or command-line flag.

## What the app does

One Windows process, running as the signed-in user, that:

1. reads the League client's local API to see when a game starts and ends;
2. opens, locks and pays out a Twitch Channel Points prediction for it;
3. checks GitHub once a day for a signed update and installs it only when
   the streamer clicks Restart to update.

It never asks for administrator rights and starts no other program except
fastframe-update's helper (a copy of itself) during an update.

## What's worth protecting

| Asset | Where it lives | Why it matters |
| --- | --- | --- |
| Twitch access and refresh token | `twitch-token.dat` in the data folder, DPAPI-encrypted; in memory while the app runs | Lets whoever holds it create, lock, pay out or cancel predictions on the channel. Scope is only `channel:manage:predictions`. |
| League client password | In memory; read from the running `LeagueClientUx.exe` each launch | Gives full access to the League client's local API for that launch. |
| Chat's Channel Points | Twitch | A wrong payout can't be undone. The app refunds instead of guessing. |
| The installed exe | Wherever the streamer unzipped it | Anything that replaces it runs as the streamer at every launch. |
| Settings and history | `settings.json`, `state.json` | Low value; decides what the next prediction asks. |

The data folder is `%APPDATA%\io.github.mythicdrop.autopredictions`.

## Who might attack it

| Actor | Can | Out of scope? |
| --- | --- | --- |
| Someone on the internet | Reach nothing directly: the app listens only on `127.0.0.1`. Could tamper with traffic to Twitch or GitHub on a hostile network, or publish a fake update. | No |
| Another program running as the same Windows user | Read and write everything the user can, including the data folder, the exe and the app's memory. | **Mostly.** See accepted risks. |
| Another user on the same PC | Reach `127.0.0.1` ports. Can't read the data folder (ACL: the user, SYSTEM, Administrators). | No |
| Someone who leaves a DLL in Downloads | Have Windows load it into the app if the exe is run from there. | No |
| A stolen backup or copied data folder | Read the files on another PC or account. | No |
| Administrator or SYSTEM malware | Anything. | Yes |

## Trust boundaries and attack surface

| Surface | Direction | Who can reach it | Protection |
| --- | --- | --- | --- |
| Data folder (`settings.json`, `state.json`, `twitch-token.dat`, `log.txt`) | Local files | The user's account | Folder ACL. The log holds phases, counts and errors, never tokens (`core/src/log.rs`). The token is DPAPI-encrypted for this user on this PC, with app-specific entropy (`core/src/secret.rs`). Writes go through a temp file and a rename. |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` entry | Registry | The user's account | Holds only the exe path and `--start-hidden`. |
| Single-instance port (fastframe-instance) | Inbound, loopback | Any local process | Bound to `127.0.0.1`. Each request must carry a random token kept in the user's profile. The only command is `show`. |
| League client API, `https://127.0.0.1:<port>` | Outbound, loopback | Whatever listens on that port | Certificate must chain to Riot's published root, `core/assets/riotgames.pem` (from <https://static.developer.riotgames.com/docs/lol/riotgames.pem>); built-in roots are off for this connection. Sends the per-launch password only after that check. |
| Twitch, `api.twitch.tv` and `id.twitch.tv` | Outbound, internet | Network path | HTTPS with Windows' certificate store (schannel). Device-code sign-in, so the app never sees the Twitch password. |
| GitHub releases | Outbound, internet | Network path, or anyone who can publish a release | HTTPS, then an Ed25519 signature on `checksums.txt` checked against the key built into the app (`native/assets/update-public-key.hex`). Unsigned or wrongly signed releases are never installed. |
| Update staging folder `.auto-predictions-update-*` next to the exe | Local files | The user's account | fastframe re-hashes the download before installing and rolls back if the new version doesn't start. |
| DLL loading | Local files | Anyone who can put a DLL next to the exe | C runtime linked statically; imports resolve from System32 only (`/DEPENDENTLOADFLAG:0x800`); runtime loads restricted with `SetDefaultDllDirectories` (`native/.cargo/config.toml`, `native/src/main.rs`). |
| Command line: `--start-hidden`, `--version`, fastframe's update flags | Process start | Whoever launches the exe | The update helper accepts a job only from a correctly named staging folder next to the installation. |
| Stream overlay | None | Nobody | A second native window that OBS captures. No port, no file. |

The app reads no other files, registers no URL handlers, loads no plugins
and runs no scripts.

## Threats and what stops them

| Threat | Mitigation | Left over |
| --- | --- | --- |
| A fake update installs malware | Ed25519 signature over the checksums, key built in, private key only in a GitHub secret | Whoever holds the private key or can change the workflow can ship an update. Actions are pinned to commit SHAs. |
| A program on another port poses as the League client to collect its password | Only Riot's root is trusted for that connection | A program that already has Riot's client key could pose as it; that program would already control League. |
| A planted DLL runs inside the app | Static C runtime, System32-only imports and runtime loads | None known. Tested with a planted `uxtheme.dll`. |
| A copied data folder or backup leaks the Twitch token | DPAPI binds the token to this user on this PC | None for a copy. |
| A crafted settings or state file breaks the app | Typed JSON parsing; settings are clamped on load (`AppSettings::sanitized`) | A bad file resets to defaults. |
| A known-vulnerable dependency | `cargo audit` in CI and before every release; SBOM attached to releases | Advisories published after a release. |
| Exploits against memory-safety bugs | Rust; ASLR, DEP, Control Flow Guard; the app's few `unsafe` blocks only call Windows APIs (process priority, DLL search, DPAPI), each with a `SAFETY` note | Bugs in dependencies' `unsafe` code. |
| Data left behind after the streamer stops using the app | Settings > Your data > Remove all my data: revokes the Twitch token, turns off Start with Windows, deletes a downloaded update and the data folder | Deleting the exe is still up to the streamer. |

## Privilege separation

There is one process at the user's own integrity level. Nothing in the app
runs elevated, and it holds no rights the user doesn't already have.
Splitting it further would not protect the token from the one actor who can
reach it (same-user malware), so the app stays one process.

## Accepted risks

- **Same-user malware.** A program running as the streamer can read the
  app's memory, call DPAPI as the streamer with the entropy (it's in the
  exe), or replace the exe. TCASVS treats this as the platform's job. The
  token's single scope limits the damage to predictions.
- **Settings and history aren't signed** (V4.3.2). Changing them takes the
  same access as reading the token, and they decide only what the next
  prediction asks.
- **Tokens aren't zeroed in memory** (V3.4.1). The app needs the token for
  the whole session, and reading memory takes same-user access anyway.
- **The exe isn't Authenticode-signed** (V2.1.7). Windows SmartScreen warns
  on first run. Signing needs a paid certificate.
- **Update downloads aren't TLS-pinned** (V2.3.4). The signature check makes
  pinning unnecessary for integrity; a network attacker can only block
  updates.

## Update design

Covered in `native/src/update.rs` and the README's "Releases" section. In
short: GitHub release → `checksums.txt` signed in CI → app verifies the
signature with its built-in key → downloads and re-hashes → installs only
on Restart to update → rolls back if the new version doesn't start. The key
can be rotated with fastframe's `additional_publisher_keys`.
