#!/usr/bin/env node
// CLI entry: `node src/index.js login` once, then `node src/index.js` while streaming.

import { readFileSync, writeFileSync, existsSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { Bot } from './bot.js';
import { discover, LcuClient } from './lcu.js';
import { deviceLogin, Helix, TokenStore } from './twitch.js';

const TOKEN_FILE = '.twitch-token.json';
const STATE_FILE = '.prediction-state.json';

function loadConfig() {
  const cfg = existsSync('config.json') ? JSON.parse(readFileSync('config.json', 'utf8')) : {};
  cfg.clientId = process.env.TWITCH_CLIENT_ID ?? cfg.clientId;
  if (!cfg.clientId) {
    console.error('Missing Twitch client ID. Put it in config.json ("clientId") or set TWITCH_CLIENT_ID. See README.');
    process.exit(1);
  }
  if (cfg.title && cfg.title.length > 45) {
    console.error('config.title must be 45 characters or fewer (Twitch limit).');
    process.exit(1);
  }
  if (cfg.windowSeconds && (cfg.windowSeconds < 30 || cfg.windowSeconds > 1800)) {
    console.error('config.windowSeconds must be between 30 and 1800.');
    process.exit(1);
  }
  return cfg;
}

const stamp = () => new Date().toLocaleTimeString();
const log = (msg) => console.log(`${stamp()} ${msg}`);

async function login(cfg) {
  const tokens = new TokenStore({ clientId: cfg.clientId, file: TOKEN_FILE });
  tokens.save(await deviceLogin(cfg.clientId));
  const me = await new Helix({ clientId: cfg.clientId, tokens }).me();
  console.log(`Logged in as ${me.login}. Now run: npm start`);
}

async function start(cfg) {
  const tokens = new TokenStore({ clientId: cfg.clientId, file: TOKEN_FILE });
  const helix = new Helix({ clientId: cfg.clientId, tokens });
  const me = await helix.me();
  log(`[twitch] logged in as ${me.login}`);

  const bot = new Bot({
    discover: () => discover({ installDir: cfg.leagueInstallDir }),
    connect: (creds) => new LcuClient(creds),
    helix,
    broadcasterId: me.id,
    store: {
      load: () => (existsSync(STATE_FILE) ? JSON.parse(readFileSync(STATE_FILE, 'utf8')) : null),
      save: (s) => writeFileSync(STATE_FILE, JSON.stringify(s, null, 2)),
    },
    config: cfg,
    log,
  });

  log('[bot] running. Type "cancel" + Enter to refund the current prediction. Ctrl+C to quit.');
  createInterface({ input: process.stdin }).on('line', (line) => {
    if (line.trim().toLowerCase() === 'cancel') bot.manualCancel().catch((e) => log(`[bot] ${e.message}`));
  });

  // One tick at a time; never overlap.
  for (;;) {
    try {
      await bot.tick();
    } catch (e) {
      log(`[bot] error: ${e.message}`);
    }
    await new Promise((r) => setTimeout(r, 2000));
  }
}

const cfg = loadConfig();
const cmd = process.argv[2] ?? 'start';
(cmd === 'login' ? login(cfg) : start(cfg)).catch((e) => {
  console.error(e.message);
  process.exit(1);
});
