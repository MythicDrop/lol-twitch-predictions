# lol-twitch-predictions

Automatic Twitch **Channel Points predictions** for League of Legends streams. No mods needed.

- **Champ select starts:** a "Will the streamer win this game?" prediction opens (Win / Lose).
- **Game ends:** it resolves from the League client's own post-game stats.
- **Remake, dodge, or crash:** it cancels the prediction, which refunds everyone's points.

It runs on the streamer's PC next to the League client. It has no dependencies and no server, and it uses no Twitch client secret.

> Viewers bet Twitch Channel Points, which aren't real money. This tool doesn't touch real money.

## Requirements

- **Node.js 18+**
- A Twitch channel that has **Channel Points** (an Affiliate/Partner feature)
- Windows or macOS with the League client installed

## Setup (once)

1. **Register a Twitch app** at <https://dev.twitch.tv/console/apps>:
   - **Client Type:** `Public`
   - **OAuth Redirect URL:** `http://localhost` (the form asks for one, but this tool doesn't use it)
   - Copy the **Client ID**.
2. **Configure:** copy `config.example.json` to `config.json` and paste your Client ID.
3. **Log in** as the streamer's Twitch account:
   ```
   npm run login
   ```
   It prints a link and a code. Open the link, enter the code and approve. The token is saved to `.twitch-token.json`. Keep that file private.

## Each stream

```
npm start
```

Leave the window open while you play. It waits for the League client and handles everything from there.
To refund the current prediction by hand, type `cancel` in the window and press Enter.

If you go 30 days without running it, the login expires (a Twitch rule for public apps). Run `npm run login` again.

## Config

`config.json`. Everything except `clientId` is optional.

| key | default | notes |
| --- | --- | --- |
| `clientId` | — | Your Twitch app's Client ID (or set the `TWITCH_CLIENT_ID` env var) |
| `title` | `Will the streamer win this game?` | 45 characters max (Twitch limit) |
| `windowSeconds` | `300` | How long betting stays open after champ select starts (30–1800) |
| `crashTimeoutSecs` | `90` | How long to wait for a crashed client before refunding |
| `queues` | see below | Which queues get a prediction |
| `leagueInstallDir` | auto | Only needed if auto-detection fails |

```json
"queues": { "soloDuo": true, "flex": true, "normals": true, "aram": false, "customs": false }
```

Bot games, TFT and Arena never get a prediction.

## How it decides

| What happens in League | What viewers see |
| --- | --- |
| Ready check accepted or declined | nothing (only champ select opens a prediction) |
| Champ select, ranked or normal | prediction opens |
| Someone dodges | canceled, points refunded |
| Game ends normally | resolved **Win** or **Lose** |
| Remake | canceled, points refunded (checked *before* win/lose) |
| Client crashes and you reconnect | stays open and resolves normally |
| Client crashes and doesn't come back within `crashTimeoutSecs` | canceled, points refunded |
| You already started a prediction by hand | the bot leaves this game alone |
| The bot is restarted mid-game | picks the prediction back up from `.prediction-state.json` |
| Twitch has a hiccup | retries; queued results survive a restart |

## How it works

- `src/lcu.js` finds the League client's local API port and password. It reads them from the `LeagueClientUx` command line, or from the `lockfile` if that fails. Then it polls `/lol-gameflow/v1/gameflow-phase`, `/lol-gameflow/v1/session` (queue type) and `/lol-end-of-game/v1/eog-stats-block` (the result) on `127.0.0.1`.
- `src/machine.js` is a pure state machine. It turns phases and stats into create, resolve and cancel decisions. Most of the edge-case logic lives here, and it's fully unit-tested.
- `src/twitch.js` handles the [device code login](https://dev.twitch.tv/docs/authentication/getting-tokens-oauth/#device-code-grant-flow) and the [Helix Predictions API](https://dev.twitch.tv/docs/api/reference/predictions). It needs one scope: `channel:manage:predictions`.
- `src/bot.js` connects them all and runs every 2 seconds.

```
npm test
```

The tests play through whole games against a fake League client and a fake Twitch: wins, remakes, dodges, crashes, restarts and API failures.

## Disclaimer

Not affiliated with or endorsed by Riot Games or Twitch. The League client API is unofficial and can change with any patch. This tool only reads from it.

## License

MIT
