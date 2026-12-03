import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Bot } from '../src/bot.js';
import { HelixError, isActivePredictionConflict, winningOutcomeId } from '../src/twitch.js';
import { parseLockfile, parseCommandLine } from '../src/lcu.js';

// --- fakes -------------------------------------------------------------

function fakeLeague() {
  const lol = {
    running: true,
    phase: 'None',
    session: { gameData: { queue: { id: 420, gameMode: 'CLASSIC', category: 'PvP' }, isCustomGame: false } },
    eog: null, // null → endpoint not ready
  };
  lol.discover = async () => (lol.running ? { port: 1234, password: 'pw' } : null);
  lol.connect = () => ({
    phase: async () => {
      if (!lol.running) throw new Error('ECONNREFUSED');
      return lol.phase;
    },
    session: async () => lol.session,
    eog: async () => {
      if (!lol.eog) throw new Error('404');
      return lol.eog;
    },
  });
  return lol;
}

function fakeTwitch() {
  const tw = { calls: [], failNext: null, n: 0 };
  const maybeFail = () => {
    if (tw.failNext) {
      const e = tw.failNext;
      tw.failNext = null;
      throw e;
    }
  };
  tw.helix = {
    createPrediction: async (a) => {
      maybeFail();
      const id = `p${++tw.n}`;
      tw.calls.push(['create', id, a.title, a.windowSeconds]);
      return { id, outcomes: [{ id: `${id}-win`, title: 'Win' }, { id: `${id}-lose`, title: 'Lose' }] };
    },
    resolvePrediction: async (a) => {
      maybeFail();
      tw.calls.push(['resolve', a.id, a.winningOutcomeId]);
    },
    cancelPrediction: async (a) => {
      maybeFail();
      tw.calls.push(['cancel', a.id]);
    },
  };
  return tw;
}

function memStore(initial = null) {
  const s = { data: initial };
  s.load = () => s.data;
  s.save = (d) => (s.data = structuredClone(d));
  return s;
}

function setup({ store = memStore(), config } = {}) {
  const lol = fakeLeague();
  const tw = fakeTwitch();
  const bot = new Bot({
    discover: lol.discover, connect: lol.connect, helix: tw.helix,
    broadcasterId: 'b1', store, config, log: () => {},
  });
  let now = 1000;
  const step = async (phase, secs = 2) => {
    if (phase) lol.phase = phase;
    now += secs;
    await bot.tick(now);
  };
  return { lol, tw, bot, store, step };
}

const win = (remake = false) => ({
  gameEndedInEarlySurrender: remake,
  queueType: 'RANKED_SOLO_5x5',
  teams: [{ isPlayerTeam: true, isWinningTeam: true }, { isPlayerTeam: false, isWinningTeam: false }],
});

// --- tests -------------------------------------------------------------

test('ranked win: opens on champ select, resolves Win after the game', async () => {
  const { lol, tw, step, store } = setup();
  await step('Lobby');
  await step('ChampSelect');
  assert.deepEqual(tw.calls, [['create', 'p1', 'Will the streamer win this game?', 300]]);
  assert.equal(store.data.open.id, 'p1');
  await step('InProgress');
  await step('WaitingForStats'); // stats not ready yet
  assert.equal(tw.calls.length, 1);
  lol.eog = win();
  await step();
  assert.deepEqual(tw.calls[1], ['resolve', 'p1', 'p1-win']);
  assert.equal(store.data.open, null);
  assert.deepEqual(store.data.pending, []);
});

test('remake refunds', async () => {
  const { lol, tw, step } = setup();
  await step('ChampSelect');
  await step('InProgress');
  lol.eog = win(true);
  await step('EndOfGame');
  assert.deepEqual(tw.calls.at(-1), ['cancel', 'p1']);
});

test('dodge refunds', async () => {
  const { tw, step } = setup();
  await step('ChampSelect');
  await step('Lobby');
  assert.deepEqual(tw.calls.at(-1), ['cancel', 'p1']);
});

test('ARAM: no prediction at all', async () => {
  const { lol, tw, step } = setup();
  lol.session = { gameData: { queue: { id: 450, gameMode: 'ARAM' }, isCustomGame: false } };
  await step('ChampSelect');
  await step('InProgress');
  assert.deepEqual(tw.calls, []);
});

test('League crashes mid-game and never comes back → refund after timeout', async () => {
  const { lol, tw, step } = setup({ config: { crashTimeoutSecs: 90 } });
  await step('ChampSelect');
  await step('InProgress');
  lol.running = false;
  await step(); // connection drops
  await step(); // process gone → synthetic None
  await step(null, 60);
  assert.equal(tw.calls.length, 1, 'no refund before the timeout');
  await step(null, 40);
  assert.deepEqual(tw.calls.at(-1), ['cancel', 'p1']);
});

test('League crashes and reconnects into the same game → still resolves', async () => {
  const { lol, tw, step } = setup({ config: { crashTimeoutSecs: 90 } });
  await step('ChampSelect');
  await step('InProgress');
  lol.running = false;
  await step();
  await step();
  lol.running = true;
  await step('Reconnect', 60);
  await step('InProgress', 120); // well past the timeout, but the game is live
  assert.equal(tw.calls.length, 1);
  lol.eog = win();
  await step('EndOfGame');
  assert.deepEqual(tw.calls.at(-1), ['resolve', 'p1', 'p1-win']);
});

test('streamer already has a prediction up → skip the game quietly', async () => {
  const { lol, tw, step } = setup();
  tw.failNext = new HelixError(400, "The broadcaster already has a prediction that's running");
  await step('ChampSelect');
  await step('InProgress');
  lol.eog = win();
  await step('EndOfGame');
  assert.deepEqual(tw.calls, []);
  await step('None');
  await step('ChampSelect'); // next game works normally
  assert.deepEqual(tw.calls, [['create', 'p1', 'Will the streamer win this game?', 300]]);
});

test('Twitch hiccup on create → retried next tick', async () => {
  const { tw, step } = setup();
  tw.failNext = new HelixError(503, 'busy');
  await step('ChampSelect');
  assert.equal(tw.calls.length, 0);
  await step();
  assert.equal(tw.calls[0][0], 'create');
});

test('Twitch hiccup on resolve → retried, and survives a restart', async () => {
  const store = memStore();
  const a = setup({ store });
  await a.step('ChampSelect');
  await a.step('InProgress');
  a.lol.eog = win();
  a.tw.failNext = new HelixError(500, 'oops');
  await a.step('EndOfGame');
  assert.equal(store.data.pending.length, 1);

  // Bot restarts; the queued resolve goes out on the first tick.
  const b = setup({ store });
  await b.step('EndOfGame');
  assert.deepEqual(b.tw.calls, [['resolve', 'p1', 'p1-win']]);
  assert.deepEqual(store.data.pending, []);
});

test('restart mid-game adopts the open prediction and resolves it', async () => {
  const store = memStore({ open: { id: 'old', outcomes: [{ id: 'w', title: 'Win' }, { id: 'l', title: 'Lose' }] }, pending: [] });
  const { lol, tw, step } = setup({ store });
  await step('InProgress');
  assert.deepEqual(tw.calls, []);
  lol.eog = win();
  await step('EndOfGame');
  assert.deepEqual(tw.calls, [['resolve', 'old', 'w']]);
});

test('restart after the game is gone refunds the leftover prediction', async () => {
  const store = memStore({ open: { id: 'old', outcomes: [] }, pending: [] });
  const { tw, step } = setup({ store });
  await step('Lobby');
  assert.deepEqual(tw.calls, [['cancel', 'old']]);
});

test('next champ select while last result never came: refund old, open new', async () => {
  const { tw, step } = setup();
  await step('ChampSelect');
  await step('InProgress');
  await step('EndOfGame'); // stats never arrive
  await step('ChampSelect');
  assert.deepEqual(tw.calls.slice(1), [['create', 'p2', 'Will the streamer win this game?', 300], ['cancel', 'p1']]);
});

test('streamer resolved it by hand on Twitch → our resolve is dropped, not retried forever', async () => {
  const { lol, tw, step, store } = setup();
  await step('ChampSelect');
  await step('InProgress');
  lol.eog = win();
  tw.failNext = new HelixError(400, 'prediction is not active');
  await step('EndOfGame');
  assert.deepEqual(store.data.pending, []);
});

test('typing cancel refunds the open prediction', async () => {
  const { tw, step, bot } = setup();
  await step('ChampSelect');
  await step('InProgress');
  await bot.manualCancel();
  assert.deepEqual(tw.calls.at(-1), ['cancel', 'p1']);
});

test('helpers', () => {
  assert.ok(isActivePredictionConflict(new HelixError(400, 'prediction event already active, only one allowed at a time')));
  assert.ok(!isActivePredictionConflict(new HelixError(500, 'already active')));
  assert.equal(winningOutcomeId([{ id: 'b', title: 'Lose' }, { id: 'a', title: 'Win' }], 'win'), 'a');
  assert.deepEqual(parseLockfile('LeagueClient:23576:50321:5OQ_HnBVe:https\n'), { pid: 23576, port: 50321, password: '5OQ_HnBVe' });
  assert.equal(parseLockfile('LeagueClient:1:2'), null);
  assert.deepEqual(
    parseCommandLine('"C:/Riot Games/LeagueClientUx.exe" "--remoting-auth-token=abc_DEF" "--app-port=54321"'),
    { port: 54321, password: 'abc_DEF' },
  );
});
