import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  PredictionMachine, State, resolveFromEog, queueGate, allowsQueueType, reconcile,
  create, resolve, cancel, DEFAULT_QUEUES,
} from '../src/machine.js';

const eog = (queueType, won, remake = false) => ({
  gameEndedInEarlySurrender: remake,
  queueType,
  teams: [
    { isPlayerTeam: false, isWinningTeam: !won },
    { isPlayerTeam: true, isWinningTeam: won },
  ],
});

function toEnd(m) {
  m.onPhase('ChampSelect');
  m.onPhase('InProgress');
  m.onPhase('EndOfGame');
}

test('full game: create on champ select, resolve win from stats', () => {
  const m = new PredictionMachine();
  for (const p of ['None', 'Lobby', 'Matchmaking', 'ReadyCheck']) assert.equal(m.onPhase(p), null);
  assert.deepEqual(m.onPhase('ChampSelect'), create());
  assert.equal(m.onPhase('GameStart'), null);
  assert.equal(m.state, State.InGame);
  assert.equal(m.onPhase('WaitingForStats'), null);
  assert.equal(m.state, State.AwaitingResult);
  assert.deepEqual(m.onEog(eog('RANKED_SOLO_5x5', true)), resolve('win'));
  assert.equal(m.onPhase('None'), null);
  assert.equal(m.state, State.Idle);
});

test('loss resolves lose', () => {
  const m = new PredictionMachine();
  toEnd(m);
  assert.deepEqual(m.onEog(eog('RANKED_FLEX_SR', false)), resolve('lose'));
});

test('ready check never creates', () => {
  const m = new PredictionMachine();
  assert.equal(m.onPhase('ReadyCheck'), null);
  assert.equal(m.onPhase('Matchmaking'), null);
  assert.equal(m.state, State.Idle);
});

test('remake refunds even though a team "won"', () => {
  const m = new PredictionMachine();
  toEnd(m);
  assert.deepEqual(m.onEog(eog('RANKED_SOLO_5x5', true, true)), cancel('remake'));
  assert.equal(m.state, State.Canceled);
});

test('dodge in champ select refunds', () => {
  const m = new PredictionMachine();
  m.onPhase('ChampSelect');
  assert.deepEqual(m.onPhase('None'), cancel('dodge'));
  assert.equal(m.state, State.Idle);
});

test('sparse stats block is "not ready", not a refund', () => {
  const m = new PredictionMachine();
  toEnd(m);
  assert.equal(m.onEog({ gameEndedInEarlySurrender: false, queueType: '', teams: [] }), null);
  assert.equal(m.state, State.AwaitingResult);
  assert.deepEqual(m.onEog(eog('RANKED_SOLO_5x5', true)), resolve('win'));
});

test('client crash: refund only after the timeout', () => {
  const m = new PredictionMachine({ crashTimeoutSecs: 90 });
  m.onPhase('ChampSelect');
  m.onPhase('InProgress');
  m.onPhase('None');
  assert.equal(m.onCrashCheck(89), null);
  assert.deepEqual(m.onCrashCheck(90), cancel('client_crash'));
});

test('a None blip followed by the game coming back is not a crash', () => {
  const m = new PredictionMachine();
  m.onPhase('ChampSelect');
  m.onPhase('InProgress');
  m.onPhase('None');
  m.onPhase('Reconnect');
  assert.equal(m.state, State.InGame);
  assert.equal(m.onCrashCheck(999), null);
});

test('manual prediction already running: no retry loop', () => {
  const m = new PredictionMachine();
  m.onPhase('ChampSelect');
  m.onCreateResult('conflict');
  assert.equal(m.state, State.ManualActive);
  assert.equal(m.onPhase('InProgress'), null);
  assert.equal(m.onPhase('EndOfGame'), null);
  assert.equal(m.onEog(eog('RANKED_SOLO_5x5', true)), null);
  assert.equal(m.onPhase('None'), null);
  assert.equal(m.state, State.Idle);
});

test('new champ select while still waiting on the last result re-arms', () => {
  const m = new PredictionMachine();
  toEnd(m);
  assert.deepEqual(m.onPhase('ChampSelect'), create());
});

test('ARAM off by default → refund; on → resolves', () => {
  assert.deepEqual(resolveFromEog(eog('ARAM', true)), cancel('aram'));
  assert.deepEqual(resolveFromEog(eog('ARAM', true), { ...DEFAULT_QUEUES, aram: true }), resolve('win'));
});

test('no player team → refund, never guess', () => {
  const block = { queueType: 'RANKED_SOLO_5x5', teams: [{ isPlayerTeam: false, isWinningTeam: true }] };
  assert.deepEqual(resolveFromEog(block), cancel('no_player_team'));
});

test('queue matrix defaults (unknown queues fail open)', () => {
  assert.ok(allowsQueueType('RANKED_SOLO_5x5'));
  assert.ok(allowsQueueType('NORMAL_DRAFT'));
  assert.ok(!allowsQueueType('ARAM'));
  assert.ok(!allowsQueueType('PRACTICETOOL'));
  assert.ok(allowsQueueType('SOMETHING_NEW'));
});

const session = (id, gameMode, isCustomGame = false, category = 'PvP') => ({
  gameData: { queue: { id, gameMode, category }, isCustomGame },
});

test('queue gate allows matchmade Summoner\'s Rift', () => {
  for (const id of [420, 440, 400, 430, 490]) assert.equal(queueGate(session(id, 'CLASSIC')), null, `queue ${id}`);
});

test('queue gate skips ARAM, customs, bots, TFT, Arena', () => {
  assert.ok(queueGate(session(450, 'ARAM')));
  assert.ok(queueGate(session(0, 'CLASSIC', true)));
  assert.ok(queueGate(session(870, 'CLASSIC', false, 'VersusAi')));
  assert.ok(queueGate(session(undefined, 'TFT')));
  assert.ok(queueGate(session(undefined, 'CHERRY')));
});

test('queue gate fails open on missing data', () => {
  assert.equal(queueGate({}), null);
  assert.equal(queueGate(undefined), null);
});

test('restart reconcile', () => {
  assert.deepEqual(reconcile('InProgress'), { adopt: State.InGame });
  assert.deepEqual(reconcile('EndOfGame'), { adopt: State.AwaitingResult });
  assert.deepEqual(reconcile('Lobby'), { intent: cancel('stale_on_restart'), next: State.Canceled });
});
