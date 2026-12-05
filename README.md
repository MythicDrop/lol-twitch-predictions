# Mythic Guess

**Auto predictions for League.** Let your Twitch chat predict every League of Legends game with Channel Points, with no mods needed.

- **Champ select starts:** a "Will I win this game?" prediction opens for your viewers (Win / Lose). Or ask about your kills or deaths instead: "Will I get 10+ kills?" (Yes / No).
- **The game ends:** it pays out automatically, using League's own post-game results.
- **Remake, dodge or crash:** the prediction is canceled and everyone gets their points back.

It's a small Windows app that runs next to the League client. There's nothing to configure, and no server or account to create.

> Predictions use Twitch Channel Points, which can't be bought or cashed out. No real money is involved, and the app never touches any.

## What you need

- Windows 10 or 11
- A Twitch channel with **Channel Points** (Affiliates and Partners have them)
- The League of Legends client

## Install

1. Download the `.zip` from the [Releases page](https://github.com/MythicDrop/lol-twitch-predictions/releases) and unzip it into a folder you'll keep. There's nothing to install.
2. Run `auto-predictions.exe`. Keep `auto-predictions-portable.txt` next to it: it's what lets the app update itself. Windows may say *"Windows protected your PC"* because the app isn't code-signed. Click **More info**, then **Run anyway**.

## First run (about a minute)

1. Click **Connect Twitch**. The app shows a code and opens Twitch in your browser. Log in as your streaming account and click **Authorize**.
2. Open League. The app finds it by itself. Click **Start**.

That's it. Keep the app running while you stream. Closing its window doesn't quit it: it keeps going from the notification area (the 🏆 by the clock). Click the trophy to bring the window back, or right-click it and choose **Quit**.

## While you stream

The app shows the live prediction as a meter: a half dial fills from the left in 🏆 Win's colour and from the right in 💀 Lose's (✅ Yes and ❌ No on a kills or deaths prediction), and a needle points at the split. The badge on top says who leads and by how much, and its number rolls when it changes. The middle says how long the prediction stays open, then LOCKED, then FINAL, and under it are the points in play. At the end only the winning side stays lit. A tag under each side's emblem says how many viewers voted for it. Under the card are the next game's prediction, a pause button, and the last week of games, grouped by stream (a 3-hour gap starts a new one), with how each one went and how many points chat put in.

The colours are yours: in **Settings → Colors** pick Neutral (graphite, blue and red), Pastel (periwinkle, mint and pink), or Custom to choose each side's colour. The window and the stream overlay both use them.

The icons are yours too: in **Settings → Icons** click any box (Win, Lose, Yes, No, Kills, Deaths or Points), press **Win + .** and pick an emoji. Clear a box to get its default back.

- **It won't cost you FPS:** the app runs at below-normal priority so League always comes first, and its window draws nothing while nothing changes (no looping animations). Idle, it uses about half a percent of one CPU core.
- **Show it on stream:** click **Overlay** (top right, next to ⚙️ Settings; its light is green while the overlay is showing) to open a window with just the scoreboard. Around the card the window is see-through. In OBS add a **Game Capture** source, set **Mode** to *Capture specific window*, pick "Prediction overlay", and tick **Allow Transparency**: the card sits straight on your stream. If your setup shows a black box instead, click the overlay and press **G** to put it on green, then capture it with **Window Capture** and add a **Chroma Key** filter. Don't minimize the overlay window while it's captured. Between games the overlay shows **NEXT GAME** and the coming question. To place it in OBS before any game, click **Show a sample on the overlay** under the card: a moving sample shows until you stop it or a prediction opens. When no prediction is coming (Twitch not connected, League closed, predictions paused, a skipped game, or a game mode that's off) it shows nothing, so setup problems never reach your stream; the Overlay light turns amber, and hovering it says why.
- **Refund a prediction:** press and hold **Hold to refund** for about a second. Everyone gets their points back. (Holding prevents accidental refunds mid-game.)
- **Next game:** pick what chat predicts: Win or lose, **Kills** (N or more), **Deaths** (N or more), or **Surprise** (a random one of the three each game). Kills and deaths are read from League's end-of-game screen, and nothing is read while you play. If they can't be read, everyone gets their points back.
- **Pause:** click **Pause** on the main screen and no predictions open until you click **Resume**. A prediction that's already open still pays out. To skip only one game, open **Next game** and click **Skip just the next game**: predictions come back by themselves after it (a dodge doesn't use it up).
- **Settings** (⚙️, top right): the question viewers see, the two answers for a Win or lose prediction (Win and Lose unless you change them, up to 25 characters), how long the prediction stays open, which game modes get predictions (ARAM and custom games are off by default), **Start with Windows** (starts in the notification area when you sign in), **Get updates automatically**, **Notify me** (a Windows notification when a prediction opens and ends; off by default, since a full-desktop capture would show it) and **Remove all my data**.
- **Updates:** once a day the app checks for a new version and downloads it in the background. It installs only when you click **Restart to update**, and that button waits until no prediction is running. After an update, the main screen links to what's new. If the new version doesn't start, the app puts the old one back.
- **Already running your own prediction?** The app leaves that game alone and picks up again next game.

If you don't open the app for 30 days, Twitch signs it out (a Twitch rule for apps like this). The app will show a **Reconnect** button.

## What happens when

| In League | Your viewers see |
| --- | --- |
| Ready check accepted or declined | nothing (only champ select opens a prediction) |
| Champ select, ranked or normal | a prediction opens |
| Someone dodges | canceled, points refunded |
| The game ends | paid out to **Win** or **Lose** (or **Yes** / **No** for a kills or deaths prediction) |
| Remake | canceled, points refunded (checked *before* win/lose) |
| League crashes and you reconnect | stays open and pays out normally |
| League crashes and doesn't come back within 90 seconds | canceled, points refunded |
| You already started a prediction yourself | the app skips this game |
| The app is closed and reopened mid-game | it picks the prediction back up |
| Twitch has a hiccup | it retries, and doesn't forget, even across a restart |

Bot games, TFT and Arena never get a prediction.

## Privacy

Everything stays on your PC. The app talks to three places: the League client on your own computer (`127.0.0.1`), Twitch's API, and, once a day unless you turn updates off, this project's GitHub releases. Your Twitch sign-in is stored encrypted (Windows DPAPI: only your Windows account on this PC can read it) in `%APPDATA%\io.github.mythicdrop.autopredictions\twitch-token.dat` and only has one permission: managing predictions on your channel. **Disconnect Twitch** in Settings deletes it. **Remove all my data** also turns off Start with Windows and deletes the whole folder. How the app is secured: [docs/threat-model.md](docs/threat-model.md) and [docs/security-checklist.md](docs/security-checklist.md).

The app keeps a log in the same folder (`log.txt`, plus `log.old.txt` once it grows past 512 KB) so bugs can be tracked down. It records what the app did and any errors, never your Twitch sign-in.

## Found a bug?

In the app, open **Settings**, scroll to **About** and click **Copy details**. That copies the version and the last lines of the log. Then click **Report a bug** (it opens [@mythicgodx on X](https://x.com/mythicgodx)) and paste them with a short note of what happened.

---

## For developers

The app is native Rust: [egui](https://github.com/emilk/egui) on [fastframe](https://fastframe.dev), one `.exe` with no web view.

```
core/src/           the bot, with no window (crate auto-predictions-core)
  prediction/       pure state machine: phases + post-game stats -> create / resolve / cancel
  lcu/              finds the League client's local API (command line, then lockfile)
  twitch.rs         device-code sign-in + Helix Predictions calls
  bot.rs            ties them together, runs every 2 seconds, persists state
  app.rs            loads and saves, signs in, carries out the streamer's clicks
native/src/         the window (crate auto-predictions)
  main.rs           starts the bot on its own thread and opens the window
  screens.rs        setup, sign-in code, main screen, Settings, Next game, overlay
  board.rs          the meter card: the dial, the badge, the pot and the vote tags
  emoji.rs          Twemoji pictures, Windows emoji defaults, and the icons you pick
  theme.rs          the palettes (Neutral, Pastel, Custom), type (Bahnschrift, read from Windows)
  update.rs         daily update check and Restart to update (fastframe-update)
native/assets/      Twemoji, the icons (see THIRD-PARTY-NOTICES.md)
                    and update-public-key.hex, the key releases are signed with
native/packaging/   auto-predictions-portable.txt, shipped next to the .exe
```

**Tests:** `cargo test` in `core/` and in `native/`. The bot tests play through whole games against a fake League client and a fake Twitch: wins, remakes, dodges, crashes, restarts, kills and deaths predictions, and API failures.

**Build:** you need Rust 1.98 or newer and the Microsoft C++ Build Tools.

```
cd native
set TWITCH_CLIENT_ID=your_client_id
cargo build --release
```

The app is `target\release\auto-predictions.exe`.

The Client ID is compiled in, so streamers never have to register a Twitch app. To get one, register an app at <https://dev.twitch.tv/console/apps> with **Client Type: Public** (the redirect URL isn't used; `http://localhost` is fine). Builds without one can still use it: put `"twitchClientId": "..."` in `%APPDATA%\io.github.mythicdrop.autopredictions\settings.json`.

**Releases:** bump `version` in `native/Cargo.toml`, commit, then push a matching tag (`git tag v0.3.1 && git push origin v0.3.1`). [`.github/workflows/release.yml`](.github/workflows/release.yml) tests, builds, and publishes the `.zip` with a `checksums.txt` signed with Ed25519. The app installs only releases signed by the key in `native/assets/update-public-key.hex`. The private key is the `UPDATE_SIGNING_KEY` repository secret and never goes in the repository. If it's lost, existing copies can't update and need one manual download.

On Windows, if linking fails with `LNK1104`, your checkout path is too long. Set `CARGO_TARGET_DIR` to a short folder.

**How it talks to League:** it reads the `LeagueClientUx` command line (`--app-port`, `--remoting-auth-token`) or the `lockfile`, then polls `/lol-gameflow/v1/gameflow-phase`, `/lol-gameflow/v1/session` (queue) and `/lol-end-of-game/v1/eog-stats-block` (result, and your kills and deaths from `localPlayer.stats`) on `127.0.0.1`.

**How it talks to Twitch:** the [Device Code Grant](https://dev.twitch.tv/docs/authentication/getting-tokens-oauth/#device-code-grant-flow) (public client, no secret) and the [Predictions API](https://dev.twitch.tv/docs/api/reference/#create-prediction), with one scope: `channel:manage:predictions`.

## Disclaimer

Mythic Guess isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.

Not affiliated with or endorsed by Twitch. The League client API is unofficial and can change with any patch. This app only reads from it.

## License

MIT. Emoji from [Twemoji](https://github.com/jdecked/twemoji) (graphics CC BY 4.0); icons from [Lucide](https://lucide.dev) (ISC). See `native/THIRD-PARTY-NOTICES.md`.
