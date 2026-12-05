# Security checklist

Measured against the **OWASP Thick Client Application Security Verification
Standard (TCASVS) 5.0**: <https://github.com/OWASP/TCASVS> (`5.0/en`,
fetched 2026-12-05). It is OWASP's verification standard for desktop apps,
the counterpart of ASVS (web) and MASVS (mobile), written for code review
and penetration testing.

**Target: Level 1** (TCASVS's baseline for every desktop app), plus the
Level 2 items that concern this app's updater and code signing.

**Reviewed:** v0.3.0 (commit 670a237), the released
`auto-predictions-v0.3.0-x86_64-pc-windows-msvc.zip`, and its source.
**Re-checked** 2026-12-05 after the fixes below, on a local release build.
Evidence comes from `dumpbin` on the released exe, ACLs read on a real
install, the source, and an end-to-end update test against a signed local
release.

Status: **Pass**, **Gap** (doesn't meet the requirement), **Partial**,
**N/A** (the app has no such feature).

## Gaps and their status

Fixed after v0.3.0, in the next release. Each fix was checked as noted.

| # | Requirement | Gap found in v0.3.0 | Status |
| --- | --- | --- | --- |
| 1 | V3.2.1, V3.3.1, V3.3.3 (L1) | The Twitch sign-in was plain JSON in `twitch-token.json`. | **Fixed.** Now `twitch-token.dat`, encrypted with DPAPI for this user on this PC plus app-specific entropy (`core/src/secret.rs`). An old file is encrypted and deleted on first start. Tests: round trip, plaintext not visible, tampered data refused, migration. |
| 2 | V2.3.5 (L1) | Imported `VCRUNTIME140.dll` and other non-KnownDLLs, searched in the exe's folder first. | **Fixed.** `+crt-static`, `/DEPENDENTLOADFLAG:0x800` and `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)` (`native/.cargo/config.toml`, `native/src/main.rs`). dumpbin: no C runtime imports, load config shows the flag. A junk `uxtheme.dll` next to the exe crashed v0.3.0 and is ignored by the new build. |
| 3 | V5.6.2 (L1) | The League client connection accepted any certificate. | **Fixed.** Trusts only Riot's published root (`core/assets/riotgames.pem`, SHA-256 `CA:8C:9D:32:…:4E:A3`); built-in roots off. Checked: the running client's chain ends at that root, the app still reads the client, and a self-signed server on `127.0.0.1` is refused ("terminated in a root certificate which is not trusted"). |
| 4 | V1.1.1, V1.1.4, V1.3.1, V1.4.1, V1.4.3 (L1) | No threat model. | **Fixed.** [threat-model.md](threat-model.md). |
| 5 | V4.6.3 (L1) | No static analysis or vulnerability scan in CI. | **Fixed, not yet run on GitHub.** `.github/workflows/ci.yml` runs clippy (warnings are errors), tests and `cargo audit` on every push; the release workflow runs the audit too. Clippy passes locally; `cargo audit` hasn't run yet (not installed here). |
| 6 | V2.1.5 (L1) | No SBOM. | **Fixed, not yet run on GitHub.** The release workflow attaches a CycloneDX 1.5 SBOM (`cargo-cyclonedx` 0.5.10). |
| 7 | V2.1.7, V5.6.4 (L2) | Not code-signed. | **Open.** Needs a paid certificate (Azure Trusted Signing or an HSM-held one). |
| 8 | V2.2.4 (L2) | Control Flow Guard off. | **Fixed.** `-C control-flow-guard=yes`. dumpbin: Control Flow Guard in the DLL characteristics, CF-instrumented guard flags. |
| 9 | V3.4.1 (L1) | Tokens are plain `String`s in memory. | **Accepted** in the threat model: the app needs the token all session, and reading memory takes same-user access. |
| 10 | V3.5.3 (L1) | Data and the Start with Windows entry stayed behind. | **Fixed.** Settings > Your data > Remove all my data: revokes the token, turns off Start with Windows, deletes a downloaded update and the data folder, then closes. Refused while a prediction is open. Checked end to end and by a test. |
| 11 | V4.3.2 (L1) | `state.json` and `settings.json` aren't signed. | **Accepted** in the threat model. |

Smaller items, fixed too:

- Actions are pinned to commit SHAs (`actions/checkout` v7.0.1 runs on Node 24; `taiki-e/install-action` v2.90.14), with `persist-credentials: false`.
- The stale comment about port 2999 in `core/src/lcu/mod.rs` is corrected.

## V1 Architecture and threat modeling

| Req | Level | Status | Evidence |
| --- | --- | --- | --- |
| V1.1.1 Threat model exists | 1 | Pass | [threat-model.md](threat-model.md). |
| V1.1.4 Threat model in the repo | 1 | Pass | `docs/threat-model.md`. |
| V1.3.1 Privilege separation documented | 1 | Pass | Threat model, "Privilege separation". |
| V1.3.4 Update design documented | 2 | Pass | Threat model, "Update design", with `native/src/update.rs` and README "Releases". |
| V1.4.1 Attack surface documented | 1 | Pass | Threat model, "Trust boundaries and attack surface". |
| V1.4.3 Desktop-specific attack vectors addressed | 1 | Pass | Threat model, "Threats and what stops them". |

The attack surface table now lives in the [threat model](threat-model.md).

## V2 Build, deployment and environment hardening

| Req | Level | Status | Evidence |
| --- | --- | --- | --- |
| V2.1.1 Automated CI/CD | 1 | Partial | `ci.yml` checks every push; `release.yml` builds, tests, audits, signs and publishes on a tag. Not shown to be reproducible. |
| V2.1.3 No test or dev features in production | 1 | Pass | The local update source is `#[cfg(debug_assertions)]` only (`native/src/update.rs`). |
| V2.1.4 Trusted, integrity-checked dependencies | 1 | Pass | crates.io and a fastframe git tag, pinned by `Cargo.lock` (checksums and commit) and built with `--locked`. Actions are SHA-pinned. |
| V2.1.5 SBOM | 1 | Pass | CycloneDX SBOM attached to each release (gap 6). |
| V2.1.6 No debug symbols or credentials | 1 | Pass | `strip = true` in the release profile. The Twitch Client ID built in is a public identifier, not a secret. |
| V2.1.7 Code-signed binaries | 2 | Gap | Gap 7. |
| V2.2.1 Compiler exploit mitigations | 1 | Pass | Rust is memory-safe. The bundled C code has `/GS` (dumpbin: `/GS=40`). |
| V2.2.2 ASLR, high entropy | 1 | Pass | dumpbin: Dynamic base, High Entropy Virtual Addresses. |
| V2.2.3 DEP/NX | 1 | Pass | dumpbin: NX compatible. |
| V2.2.4 Control Flow Guard | 2 | Pass | dumpbin: Control Flow Guard (gap 8). |
| V2.2.6 OS protections not weakened at runtime | 2 | Pass | The only runtime change is a lower process priority (`SetPriorityClass`, `core/src/app.rs:317`). |
| V2.3.1 Installer checks itself | 1 | N/A | Portable zip, no installer. `checksums.txt` is published next to it. |
| V2.3.2 No insecure temp files | 1 | Pass | Writes go through `.tmp` files in the per-user data folder. Update staging sits next to the exe. |
| V2.3.3 Updates signature-checked against a separate trust anchor | 1 | Pass | Ed25519 key built in (`native/assets/update-public-key.hex`). Tested end to end, and the v0.3.0 release signature verifies. |
| V2.3.4 Update TLS pinning, fails closed | 2 | Partial | HTTPS, no pinning. The signature check fails closed: with no valid signature, nothing installs. |
| V2.3.5 Safe DLL search order | 1 | Pass | Gap 2. |
| V2.4.1 Least privilege | 1 | Pass | Runs as the user and never asks for elevation. |
| V2.4.2 Rule of 2 | 1 | Pass | Memory-safe language and no elevation. |
| V2.4.3, V2.4.5 File and config permissions | 1 | Pass | Data folder ACL checked. Registry entry is under HKCU. |
| V2.4.7 IPC security | 2 | Pass | Loopback-only port with a token check (fastframe-instance). |

## V3 Data storage and protection

| Req | Level | Status | Evidence |
| --- | --- | --- | --- |
| V3.2.1 No plaintext secrets in files | 1 | Pass | Token DPAPI-encrypted (gap 1). |
| V3.2.2 No secrets in the registry | 1 | Pass | The Run entry holds only the exe path. |
| V3.2.3 No sensitive data in logs | 1 | Pass | Every `eprintln!` checked: phases, counts and error messages, no tokens. After an update, these lines go to `helper.log` in the staging folder. |
| V3.2.4 No secrets in the binary | 1 | Pass | Only the public Client ID and the public update key. |
| V3.3.1, V3.3.3 Tokens in OS secure storage | 1 | Pass | DPAPI (gap 1). |
| V3.4.1 Secrets cleared from memory | 1 | Accepted | Gap 9, in the threat model. |
| V3.4.3 Clipboard | 1 | Pass | Copy puts only the one-time Twitch device code on the clipboard. |
| V3.5.1, V3.5.2 Temp files | 1 | Pass | No sensitive temp files outside the per-user folder. |
| V3.5.3 Cleanup on sign-out or uninstall | 1 | Pass | **Disconnect Twitch** deletes and revokes the token. **Remove all my data** clears everything the app left on the PC (gap 10). |

## V4 Code quality and exploit mitigation

| Req | Level | Status | Evidence |
| --- | --- | --- | --- |
| V4.1.2, V4.1.4 No command injection | 1 | Pass | No shell. The League process is read through `sysinfo`. The only spawn is fastframe's helper, by its own path. |
| V4.1.3 Input length and validation | 1 | Pass | Title capped at 45, answers at 25, both trimmed. Hand-edited settings are cleaned up on load (`AppSettings::sanitized`). |
| V4.1.5 Path traversal and ZipSlip | 1 | Pass | The only archive unpacked is a signature-verified update (fastframe). |
| V4.1.6 Safe file parsing | 1 | Pass | Only the app's own JSON, read with typed serde. |
| V4.1.7 IPC input validated | 1 | Pass | The single-instance handler accepts only `show`. |
| V4.1.8 No dynamic code | 1 | Pass | None. |
| V4.2.1 to V4.2.4 Memory safety | 1 | Pass | Rust. The app's one `unsafe` block is a single `SetPriorityClass` call. |
| V4.2.5 Symlink-safe file operations | 1 | Pass | All files sit in the per-user data folder. |
| V4.3.1, V4.3.3 Safe deserialization | 1 | Pass | Typed serde JSON. No XML, no object deserialization. |
| V4.3.2 Integrity of stored data | 1 | Accepted | Gap 11, in the threat model. |
| V4.5.1, V4.5.2 No dark patterns or forced unsafe steps | 1 | Pass | Refunds take a deliberate hold. Nothing asks you to turn off security. The SmartScreen warning is gap 7. |
| V4.5.3 URL handlers | 1 | N/A | None registered. |
| V4.5.5 Paste and drop input | 1 | Pass | Pasted text goes through the same length caps. |
| V4.6.1 Safe error handling | 1 | Pass | Messages are plain English. No stack traces or paths shown. |
| V4.6.3 SAST in CI | 1 | Pass | Clippy and `cargo audit` in CI (gap 5). |
| V4.6.8 Native call results checked | 1 | Partial | Rust `Result` everywhere. Some best-effort calls are deliberately ignored (`let _ =`), such as the token revoke. |

## V5 Cryptography

| Req | Level | Status | Evidence |
| --- | --- | --- | --- |
| V5.2.2 No custom crypto | 2 | Pass | Ed25519 through `ring` (fastframe). TLS through Windows schannel. |
| V5.3.1, V5.3.2 No deprecated algorithms | 1 | Pass | Ed25519 and SHA-256. |
| V5.5.2 No hardcoded symmetric keys | 1 | Pass | None. |
| V5.6.1 TLS 1.2+ | 1 | Pass | Windows' TLS stack, under OS policy. |
| V5.6.2 Server certificates validated | 1 | Pass | Twitch and GitHub through Windows' store; the League client against Riot's root (gap 3). |
| V5.6.4 Update signatures checked before applying | 2 | Pass | See V2.3.3. |

The signing key's handling (generation, storage, rotation) is written up in
the README's "Releases" section. Rotation uses fastframe's
`additional_publisher_keys`.

## V6 Network communication

| Req | Level | Status | Evidence |
| --- | --- | --- | --- |
| V6.1.1, V6.1.2 TLS everywhere | 1 | Pass | Every connection is HTTPS with certificate checks. |
| V6.2.1, V6.2.2 No exposed services | 1 | Pass | Only the single-instance port: `127.0.0.1`, random port, token required. |
| V6.3.1, V6.3.2 No tokens in URLs or plaintext | 1 | Pass | Tokens go in `Authorization` headers. The revoke call sends the token in a POST body over HTTPS. |
| V6.5 License servers | 1 | N/A | None. |

## Not covered by TCASVS

TCASVS is about security. It doesn't cover accessibility, crash reporting,
privacy-law obligations or general release quality. Those need a separate
checklist.
