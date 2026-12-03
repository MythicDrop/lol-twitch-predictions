// Twitch auth (Device Code Grant, public client — no client secret) and the
// Helix Predictions calls.
//
// Docs:
//   https://dev.twitch.tv/docs/authentication/getting-tokens-oauth/#device-code-grant-flow
//   https://dev.twitch.tv/docs/authentication/refresh-tokens/
//   https://dev.twitch.tv/docs/api/reference/predictions

import { readFileSync, writeFileSync } from 'node:fs';

const ID = 'https://id.twitch.tv/oauth2';
const HELIX = 'https://api.twitch.tv/helix';
export const SCOPES = 'channel:manage:predictions';
export const OUTCOME_TITLES = ['Win', 'Lose'];

export class HelixError extends Error {
  constructor(status, message) {
    super(message);
    this.status = status;
  }
}

/**
 * Twitch rejects a create with HTTP 400 while another prediction is running.
 * The docs word it "already has a prediction that's running"; the live API
 * has also been seen returning "...already active, only one allowed at a time".
 */
export function isActivePredictionConflict(err) {
  if (!(err instanceof HelixError) || err.status !== 400) return false;
  const m = err.message.toLowerCase();
  return m.includes('already active') || m.includes('already has a prediction');
}

async function postForm(fetchImpl, url, params) {
  const res = await fetchImpl(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
    body: new URLSearchParams(params).toString(),
  });
  const json = await res.json().catch(() => ({}));
  return { ok: res.ok, status: res.status, json };
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Interactive one-time login. Prints a code; resolves with a token record. */
export async function deviceLogin(clientId, { fetchImpl = fetch, log = console.log } = {}) {
  const start = await postForm(fetchImpl, `${ID}/device`, { client_id: clientId, scopes: SCOPES });
  if (!start.ok) throw new Error(`device flow start failed: ${JSON.stringify(start.json)}`);
  const { device_code, user_code, verification_uri, interval = 5, expires_in = 1800 } = start.json;

  log(`\nOpen ${verification_uri} and enter code: ${user_code}\n`);

  let wait = interval * 1000;
  const deadline = Date.now() + expires_in * 1000;
  while (Date.now() < deadline) {
    await sleep(wait);
    const r = await postForm(fetchImpl, `${ID}/token`, {
      client_id: clientId,
      scopes: SCOPES,
      device_code,
      grant_type: 'urn:ietf:params:oauth:grant-type:device_code',
    });
    if (r.ok) return toRecord(r.json);
    const msg = String(r.json?.message ?? '');
    if (msg === 'authorization_pending') continue;
    if (msg === 'slow_down') {
      wait += 5000;
      continue;
    }
    throw new Error(`device login failed: ${msg || r.status}`);
  }
  throw new Error('device login timed out');
}

function toRecord(j) {
  return {
    access_token: j.access_token,
    refresh_token: j.refresh_token,
    expires_at: Date.now() + (j.expires_in ?? 0) * 1000,
  };
}

/** Holds the token on disk and refreshes it. Device-flow refresh tokens are single-use. */
export class TokenStore {
  constructor({ clientId, file, fetchImpl = fetch }) {
    this.clientId = clientId;
    this.file = file;
    this.fetchImpl = fetchImpl;
    try {
      this.record = JSON.parse(readFileSync(file, 'utf8'));
    } catch {
      this.record = null;
    }
  }

  save(record) {
    this.record = record;
    writeFileSync(this.file, JSON.stringify(record, null, 2), { mode: 0o600 });
  }

  async accessToken() {
    if (!this.record) throw new Error('not logged in — run `npm run login`');
    if (Date.now() > this.record.expires_at - 60_000) await this.refresh();
    return this.record.access_token;
  }

  async refresh() {
    const r = await postForm(this.fetchImpl, `${ID}/token`, {
      client_id: this.clientId, // public client: no client_secret
      grant_type: 'refresh_token',
      refresh_token: this.record?.refresh_token ?? '',
    });
    if (!r.ok) {
      throw new Error(
        `token refresh failed (${r.json?.message ?? r.status}). Public-client refresh tokens expire after 30 days — run \`npm run login\` again.`,
      );
    }
    this.save(toRecord(r.json));
  }
}

/** Helix client. `fetchImpl` is injectable so tests run with no network. */
export class Helix {
  constructor({ clientId, tokens, fetchImpl = fetch }) {
    this.clientId = clientId;
    this.tokens = tokens;
    this.fetchImpl = fetchImpl;
  }

  async call(method, path, body, retried = false) {
    const res = await this.fetchImpl(`${HELIX}${path}`, {
      method,
      headers: {
        Authorization: `Bearer ${await this.tokens.accessToken()}`,
        'Client-Id': this.clientId,
        'Content-Type': 'application/json',
      },
      body: body ? JSON.stringify(body) : undefined,
    });
    if (res.status === 401 && !retried) {
      await this.tokens.refresh();
      return this.call(method, path, body, true);
    }
    const text = await res.text();
    if (!res.ok) throw new HelixError(res.status, `${method} ${path} → ${res.status}: ${text}`);
    return text ? JSON.parse(text) : {};
  }

  /** The broadcaster id of whoever owns the token. */
  async me() {
    const j = await this.call('GET', '/users');
    const u = j?.data?.[0];
    if (!u?.id) throw new Error('could not read the logged-in Twitch user');
    return { id: u.id, login: u.login };
  }

  async createPrediction({ broadcasterId, title, windowSeconds }) {
    const j = await this.call('POST', '/predictions', {
      broadcaster_id: broadcasterId,
      title,
      outcomes: OUTCOME_TITLES.map((t) => ({ title: t })),
      prediction_window: windowSeconds,
    });
    const d = j?.data?.[0];
    if (!d?.id || !Array.isArray(d.outcomes)) throw new HelixError(502, 'unexpected create response');
    return { id: d.id, outcomes: d.outcomes.map((o) => ({ id: o.id, title: o.title })) };
  }

  resolvePrediction({ broadcasterId, id, winningOutcomeId }) {
    return this.call('PATCH', '/predictions', {
      broadcaster_id: broadcasterId,
      id,
      status: 'RESOLVED',
      winning_outcome_id: winningOutcomeId,
    });
  }

  /** CANCELED refunds every viewer's Channel Points. */
  cancelPrediction({ broadcasterId, id }) {
    return this.call('PATCH', '/predictions', { broadcaster_id: broadcasterId, id, status: 'CANCELED' });
  }
}

/** Map 'win'/'lose' to the outcome id recorded at create time (by title, not order). */
export function winningOutcomeId(outcomes, outcome) {
  const want = outcome === 'win' ? 'win' : 'lose';
  const hit = outcomes.find((o) => String(o.title).toLowerCase() === want);
  if (!hit) throw new Error(`no "${want}" outcome among ${outcomes.map((o) => o.title).join(', ')}`);
  return hit.id;
}
