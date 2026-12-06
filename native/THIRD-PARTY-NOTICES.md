# Third-party notices

What ships inside the app, and under which licence.

| Part | Where | Licence |
| --- | --- | --- |
| Twemoji 17.0.3 (Twitter, Inc. and other contributors, maintained at github.com/jdecked/twemoji) | `assets/emoji/` | Graphics: CC BY 4.0, see `assets/emoji/LICENSE-GRAPHICS.txt` |
| Lucide icons | `assets/icons/` (all but `twitch.svg`) | ISC, see `assets/icons/LUCIDE-LICENSE.txt` |
| Colour values from Radix Colors (WorkOS), for the Bubblegum, Monochrome, Redline and Navy palettes | `src/theme.rs` | MIT |
| Glide curve ported from ola (Copyright (c) 2019 Francisco Presencia, github.com/franciscop/ola), for the counters and the needle | `src/board.rs` | MIT |
| Fonts for the card: Fredoka (The Fredoka Project Authors), Lilita One (Juan Montoreano), Bungee (The Bungee Project Authors), Unbounded (The Unbounded Project Authors; ExtraBold, cut to Latin) and Chakra Petch Bold (The Chakra Petch Project Authors), from github.com/google/fonts | `assets/fonts/`, built into the app | SIL Open Font License 1.1, see `assets/fonts/OFL-*.txt` (also in the release zip's `licenses` folder) |
| Twitch glyph from Simple Icons | `assets/icons/twitch.svg` | CC0 1.0 |
| Segoe UI Emoji (Microsoft), for some default icons and the ones you pick in Settings | Not shipped: read from `C:\Windows\Fonts\seguiemj.ttf` on your own PC | Part of Windows |
| fastframe (crmne) | Rust dependency | MIT |
| egui / eframe | Rust dependency | MIT OR Apache-2.0 |

The Twitch glyph is a trademark of Twitch Interactive, Inc., used here only to
show that the app connects to Twitch. This app is not endorsed by Riot Games or
Twitch.

The Bahnschrift font is not shipped: the app reads it from Windows
(`%WINDIR%\Fonts\bahnschrift.ttf`) and falls back to egui's own fonts
without it.
