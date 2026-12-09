# Mythic Guess

**Automatic Twitch predictions for League of Legends.** Your chat bets Channel Points on every game you play, and you never touch the Predictions menu again.

<p align="center">
  <img src="docs/screenshot.png" alt="The Mythic Guess overlay during a live prediction, in the Neutral palette: Will I win? above a half dial at 80% Win, 23 and 19 votes, 1:35 left, 34,068 points in play" width="360">
</p>

<p align="center">
  <a href="https://github.com/MythicDrop/lol-twitch-predictions/releases/download/v0.6.4/auto-predictions-v0.6.4-x86_64-pc-windows-msvc-setup.exe"><b>⬇ Download for Windows</b></a> (free, 5.2 MB)
  &nbsp;·&nbsp;
  <a href="#quick-start">Quick start</a>
  &nbsp;·&nbsp;
  <a href="#faq">FAQ</a>
  &nbsp;·&nbsp;
  <a href="https://ko-fi.com/mythicgodx">Support on Ko-fi</a>
</p>

## What it does

| In League | On your Twitch channel |
| --- | --- |
| Champ select starts | A prediction opens: **"Will I win this game?"** (Win / Lose) |
| The game ends | It pays out by itself, using League's own end-of-game result |
| Remake, dodge, or League crashes for good | It's canceled and everyone gets their points back |

That's the whole job. No mods clicking buttons, no forgetting to close a prediction mid-game, no paying out the wrong side.

**Also:**

- **Other questions.** Ask "Will I get 10+ kills?" or "Will I die 5+ times?" instead, or pick **Surprise** for a random question each game.
- **A stream overlay, in 11 styles.** Scorebug, Keycaps, Chat bubbles, Tale of the tape and more: a live look at how chat is voting, see-through around the edges, ready for OBS. The points and votes count up as they come in, and the winning side gets a moment when it pays out.
- **Your colours, font and icons.** Pick one of six palettes or your own card and side colours, one of six fonts for the card's numbers and words, and swap any icon for an emoji.
- **No awkward empty predictions.** Turn on **Refund if chat is quiet** and a prediction that closes with too few people, or with nobody on one side, quietly gives everyone their points back. Nothing shows on stream.
- **Stays out of the way.** It runs at low priority so League always comes first, idles at about half a percent of one CPU core, and lives in the notification area by the clock.
- **Free, with the source code public.** No account, no server, no ads.

> Predictions use Twitch **Channel Points**, which can't be bought or cashed out. No real money is involved, and the app never touches any.

## What you need

- Windows 10 or 11
- A Twitch channel with **Channel Points** turned on
- The League of Legends client

## Quick start

**1. Download and install.** [Click here to download the app](https://github.com/MythicDrop/lol-twitch-predictions/releases/download/v0.6.4/auto-predictions-v0.6.4-x86_64-pc-windows-msvc-setup.exe) and open the file. Windows will probably stop it the first time. That's expected (see [why](#why-does-windows-say-windows-protected-your-pc)):

> **Windows protected your PC** → click **More info** → click **Run anyway**

**2. Click Install.** It doesn't ask for admin, and it opens Mythic Guess when it's done. Next time, open it from the Start menu or the desktop.

Prefer no installer? Each [release](https://github.com/MythicDrop/lol-twitch-predictions/releases/latest) also has a `.zip`: extract it anywhere and run `auto-predictions.exe`.

**3. Connect Twitch.** Click **Connect Twitch**. The app shows a short code and opens Twitch in your browser. Sign in as your **streaming** account, enter the code if Twitch asks for it, and click **Authorize**.

**4. Open League.** The app finds the client by itself. Click **Start**.

**Done.** Queue up: the prediction opens at champ select and pays out when the game ends. Keep the app running while you stream.

### Add the overlay to OBS (optional)

1. In the app, click **Overlay** (top right). A window with just the meter opens.
2. To place it before your first game, click **Show a sample on the overlay** under the card.
3. In OBS, add a **Game Capture** source. Set **Mode** to *Capture specific window*, pick **Prediction overlay**, and tick **Allow Transparency**. Only the card shows on stream.
4. If you get a black box instead: click the overlay window and press **G** to turn its background green, capture it with **Window Capture**, and add a **Chroma Key** filter.

Don't minimize the overlay window while OBS captures it. When no prediction is coming (Twitch not connected, League closed, paused, or a skipped game) the overlay shows nothing, so setup problems never reach your stream.

## Using it

- **Next game.** Click the **Next game** panel to choose what chat predicts: Win or lose, **Kills** (N or more), **Deaths** (N or more), or **Surprise**. Kills and deaths are read from League's end-of-game screen. If they can't be read, everyone gets their points back.
- **Pause.** The pause button stops predictions until you resume. A prediction that's already open still pays out.
- **Skip one game.** In **Next game**, click **Skip just the next game**. Predictions come back by themselves after it, and a dodge doesn't use it up.
- **Refund.** Press and hold **Hold to refund** for about a second. Holding prevents accidental refunds mid-game.
- **Recent games.** The main screen lists the last week of games, grouped by stream, with how each went and how many points chat put in.
- **Close the window.** The app keeps running in the notification area (the 🔮 by the clock). Click the crystal ball to bring the window back, or right-click it and choose **Quit**.
- **Settings** (⚙️, top right):
  - **Colors**: Neutral, Pastel, Bubblegum, Monochrome, Redline, Navy, or Custom, where you pick the card's colour and each side's.
  - **Icons**: click a box, press **Win + .** and pick any emoji.
  - **Question and answers**: the question viewers see, the answer names (up to 25 characters), how long voting stays open, and **Refund if chat is quiet** (off by default): when voting closes with fewer people than you pick (2, 3, 5 or 10), or nobody on one side, everyone gets their points back and the overlay shows no result.
  - **Games**: which queues get predictions. ARAM and custom games are off by default. Bot games, TFT and Arena never get one.
  - **Startup and updates**: **Start with Windows** (starts in the notification area), **Get updates automatically**, and **Notify me** (a Windows notification when a prediction opens and ends; off by default, since a full-desktop capture would show it).
  - **Your data**: **Remove all my data**.

### What happens when

| In League | Your viewers see |
| --- | --- |
| Ready check accepted or declined | nothing (only champ select opens a prediction) |
| Champ select, ranked or normal | a prediction opens |
| Someone dodges | canceled, points refunded |
| Voting closes with too few people or nobody on one side, and **Refund if chat is quiet** is on | canceled, points refunded, no result on the overlay |
| The game ends | paid out to **Win** or **Lose** (or **Yes** / **No** for kills or deaths) |
| Remake | canceled, points refunded (checked *before* win/lose) |
| League crashes and you reconnect | stays open and pays out normally |
| League crashes and doesn't come back within 90 seconds | canceled, points refunded |
| You already started a prediction yourself | the app leaves that game alone |
| The app is closed and reopened mid-game | it picks the prediction back up |
| Twitch has a hiccup | it retries, and doesn't forget, even across a restart |

## FAQ

### Why does Windows say "Windows protected your PC"?

That's Microsoft Defender **SmartScreen**. It warns about any app that isn't code-signed and hasn't been downloaded by many people yet. Code-signing certificates cost hundreds of dollars a year, and this is a free project, so the app isn't signed. It doesn't mean a virus was found.

Click **More info**, then **Run anyway**.

If you'd rather check first:

- The source code is all here, and every release is built from it by [GitHub Actions](.github/workflows/release.yml), not on someone's PC.
- Each release has a `checksums.txt`. In PowerShell, run `Get-FileHash .\auto-predictions-v*-setup.exe` (or the `.zip`) and compare the hash with the one listed for that file.

Some antivirus programs are also wary of new unsigned apps. If yours quarantines it, you can restore it and add an exception, or report the file to your antivirus as a false positive.

### Can it get my League account banned?

It doesn't touch the game itself: it never reads game memory or injects anything. It only asks the League **client** on your own PC (the launcher) what phase you're in, which queue you're playing, and the end-of-game results, through the client's local API. It only reads; it never changes anything in League.

### Do I need to be an Affiliate or Partner?

No. Your channel needs Channel Points turned on. If you can start a prediction on your channel yourself, you're set.

### Does it cost anything?

No. It's free, and the source code is public. If you'd like to support it, there's [Ko-fi](https://ko-fi.com/mythicgodx).

### Can I use it on a monetized stream?

Yes. Use it on any stream, including one that makes money. What the license doesn't allow is selling the app, or offering a copy or clone of it (paid or free) as a competing product. See [License](#license).

### Does it lower my FPS?

It runs at below-normal priority so League always comes first, and its window only redraws when something changes. Idle, it uses about half a percent of one CPU core.

### Mac or Linux?

Windows only for now.

### It says "Reconnect"

If you don't open the app for 30 days, Twitch signs it out. That's a Twitch rule for apps like this. Click **Reconnect** and approve it again.

### Nothing happened at champ select

Check the main screen: it says why. The usual causes:

- Twitch isn't connected, or the channel doesn't have Channel Points turned on.
- Predictions are paused, or you skipped this game.
- That game mode is off in **Settings → Games**.
- You already had a prediction running on your channel.

### How do I update?

The app checks once a day and downloads new versions in the background. It installs only when you click **Restart to update**, and that button waits until no prediction is running. If the new version doesn't start, the app puts the old one back. The `.zip` copy needs `auto-predictions-portable.txt` kept next to the `.exe`: it's what lets that copy update itself.

### How do I uninstall?

In **Settings → Your data**, click **Remove all my data**, then click it again to confirm. That signs out of Twitch, turns off Start with Windows and deletes the app's settings. Then quit the app (right-click the 🔮 → **Quit**) and uninstall **Mythic Guess** in Windows **Settings → Apps → Installed apps** (or, for the `.zip` copy, delete its folder).

## Privacy

Everything stays on your PC. The app talks to three places:

1. The League client on your own computer (`127.0.0.1`).
2. Twitch's API.
3. This project's GitHub releases, once a day, unless you turn updates off.

Your Twitch sign-in is stored encrypted with Windows DPAPI, so only your Windows account on this PC can read it. It has exactly one permission: managing predictions on your channel. It's in `%APPDATA%\io.github.mythicdrop.autopredictions\twitch-token.dat`, and **Disconnect Twitch** in Settings deletes it.

The app keeps a log in the same folder (`log.txt`, plus `log.old.txt` once it grows past 512 KB) so bugs can be tracked down. It records what the app did and any errors, never your Twitch sign-in.

How the app is secured: [docs/threat-model.md](docs/threat-model.md) and [docs/security-checklist.md](docs/security-checklist.md).

## Found a bug?

In the app, open **Settings**, scroll to **About** and click **Copy details**. That copies the version and the last lines of the log. Then either:

- [open an issue](https://github.com/MythicDrop/lol-twitch-predictions/issues) here, or
- click **Report a bug** in the app (it opens [@mythicgodx on X](https://x.com/mythicgodx)),

and paste the details with a short note of what happened.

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
  board.rs          the meter card: the question, the dial and its share, the pot and the vote tags,
                    and how they move (counting up, the payout and refund)
  emoji.rs          Twemoji pictures, Windows emoji defaults, and the icons you pick
  theme.rs          the palettes (built-in, or one card colour and two sides), type (Bahnschrift, read from Windows)
  tray.rs           the notification-area icon and Windows notifications
  when.rs           local dates and times for Recent games
  update.rs         daily update check and Restart to update (fastframe-update)
native/assets/      Twemoji, the icons (see THIRD-PARTY-NOTICES.md)
                    and update-public-key.hex, the key releases are signed with
native/packaging/   installer.iss (the Inno Setup program) and the marker files next to the .exe:
                    auto-predictions-installer.txt (setup) or -portable.txt (.zip)
```

**Tests:** `cargo test` in `core/` and in `native/`. The bot tests play through whole games against a fake League client and a fake Twitch: wins, remakes, dodges, crashes, restarts, kills and deaths predictions, skipped games, and API failures.

**Build:** you need Rust 1.98 or newer and the Microsoft C++ Build Tools.

```
cd native
set TWITCH_CLIENT_ID=your_client_id
cargo build --release
```

The app is `target\release\auto-predictions.exe`.

The Client ID is compiled in, so streamers never have to register a Twitch app. To get one, register an app at <https://dev.twitch.tv/console/apps> with **Client Type: Public** (the redirect URL isn't used; `http://localhost` is fine). Builds without one can still use it: put `"twitchClientId": "..."` in `%APPDATA%\io.github.mythicdrop.autopredictions\settings.json`.

**Releases:** bump `version` in `native/Cargo.toml` and the two download links at the top of this README, commit, then push a matching annotated tag (`git tag -a v0.5.1 -m "Release 0.5.1" && git push origin v0.5.1`). [`.github/workflows/release.yml`](.github/workflows/release.yml) tests, builds, and publishes the setup program and the `.zip` with a `checksums.txt` signed with Ed25519. The app installs only releases signed by the key in `native/assets/update-public-key.hex`. The private key is the `UPDATE_SIGNING_KEY` repository secret and never goes in the repository. If it's lost, existing copies can't update and need one manual download.

On Windows, if linking fails with `LNK1104`, your checkout path is too long. Set `CARGO_TARGET_DIR` to a short folder.

**How it talks to League:** it reads the `LeagueClientUx` command line (`--app-port`, `--remoting-auth-token`) or the `lockfile`, then polls `/lol-gameflow/v1/gameflow-phase`, `/lol-gameflow/v1/session` (queue) and `/lol-end-of-game/v1/eog-stats-block` (result, and your kills and deaths from `localPlayer.stats`) on `127.0.0.1`.

**How it talks to Twitch:** the [Device Code Grant](https://dev.twitch.tv/docs/authentication/getting-tokens-oauth/#device-code-grant-flow) (public client, no secret) and the [Predictions API](https://dev.twitch.tv/docs/api/reference/#create-prediction), with one scope: `channel:manage:predictions`.

## Disclaimer

Mythic Guess isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.

Not affiliated with or endorsed by Twitch. The League client API is unofficial and can change with any patch. This app only reads from it.

## License

[PolyForm Shield 1.0.0](LICENSE): use it for anything, including on monetized streams, and change it, but don't sell it or offer it (or anything based on it) as a competing product, paid or free. Versions 0.4.0 and earlier were released under MIT.

Emoji from [Twemoji](https://github.com/jdecked/twemoji) (graphics CC BY 4.0); icons from [Lucide](https://lucide.dev) (ISC); the card fonts Fredoka, Lilita One, Bungee, Unbounded and Chakra Petch from [Google Fonts](https://github.com/google/fonts) (SIL Open Font License 1.1); the counters' motion is ported from [ola](https://github.com/franciscop/ola) (MIT). See `native/THIRD-PARTY-NOTICES.md`.
