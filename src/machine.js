// The prediction state machine. Pure: no I/O, no timers.
//
// Feed it League client gameflow phases and end-of-game stats blocks; it
// returns *intents* ({type:'create'} / {type:'resolve', outcome} /
// {type:'cancel', reason}) that the bot then carries out against Twitch.

export const State = Object.freeze({
  Idle: 'Idle',
  ChampSelect: 'ChampSelect',
  InGame: 'InGame',
  AwaitingResult: 'AwaitingResult',
  ManualActive: 'ManualActive', // the streamer already has a prediction up
  Resolved: 'Resolved',
  Canceled: 'Canceled',
});

// LCU gameflow phases, in observed order:
// None → Lobby → Matchmaking → ReadyCheck → ChampSelect → GameStart →
// InProgress → WaitingForStats → PreEndOfGame → EndOfGame → None
const ENDING = new Set(['WaitingForStats', 'PreEndOfGame', 'EndOfGame']);
const LIVE = new Set(['GameStart', 'InProgress', 'Reconnect']);
const OPEN = new Set([State.ChampSelect, State.InGame, State.AwaitingResult]);

export const DEFAULT_QUEUES = Object.freeze({
  soloDuo: true,
  flex: true,
  normals: true, // quickplay, normal draft, normal blind
  aram: false,
  customs: false,
});

export const create = () => ({ type: 'create' });
export const resolve = (outcome) => ({ type: 'resolve', outcome });
export const cancel = (reason) => ({ type: 'cancel', reason });

export class PredictionMachine {
  constructor({ queues = DEFAULT_QUEUES, crashTimeoutSecs = 90 } = {}, state = State.Idle) {
    this.queues = { ...DEFAULT_QUEUES, ...queues };
    this.crashTimeoutSecs = crashTimeoutSecs;
    this.state = state;
  }

  hasOpenPrediction() {
    return OPEN.has(this.state);
  }

  /** A gameflow phase transition. Returns an intent or null. */
  onPhase(phase) {
    const s = this.state;

    // ChampSelect is the ONLY create trigger. Never pre-arm on ReadyCheck:
    // ReadyCheck → Matchmaking is a normal declined-queue bounce.
    if (phase === 'ChampSelect') {
      if (s === State.Idle || s === State.Resolved || s === State.Canceled || s === State.AwaitingResult) {
        // From AwaitingResult: the last game's stats never arrived and the
        // streamer is already queued again. The bot cancels the stale one first.
        this.state = State.ChampSelect;
        return create();
      }
      return null;
    }

    // Lobby fell apart in champ select (someone dodged) → refund.
    if (s === State.ChampSelect && (phase === 'None' || phase === 'Lobby' || phase === 'Matchmaking')) {
      this.state = State.Idle;
      return cancel('dodge');
    }

    if (s === State.ChampSelect && (phase === 'GameStart' || phase === 'InProgress')) {
      this.state = State.InGame;
      return null;
    }

    // Phase alone can't tell a remake from a real game — wait for the EOG block.
    if ((s === State.InGame || s === State.AwaitingResult) && ENDING.has(phase)) {
      this.state = State.AwaitingResult;
      return null;
    }

    if ((s === State.Resolved || s === State.Canceled || s === State.ManualActive) && phase === 'None') {
      this.state = State.Idle;
      return null;
    }

    // InProgress → None with no WaitingForStats: maybe a client crash, maybe a
    // blip. Don't cancel yet; onCrashCheck() decides after a timeout.
    if (s === State.InGame && phase === 'None') {
      this.state = State.AwaitingResult;
      return null;
    }

    // The "crash" was a blip — the same game is live again.
    if (s === State.AwaitingResult && LIVE.has(phase)) {
      this.state = State.InGame;
      return null;
    }

    return null;
  }

  /** Twitch's answer to a create: 'created' | 'conflict' | 'failed'. */
  onCreateResult(result) {
    if (result === 'conflict') this.state = State.ManualActive; // no retry loop
  }

  /** The end-of-game stats block. The authoritative resolve point. */
  onEog(eog) {
    if (!this.hasOpenPrediction()) return null;
    // The endpoint can answer 200 before it's populated. Not a result — keep waiting.
    if (!eog || !Array.isArray(eog.teams) || eog.teams.length === 0) return null;
    const intent = resolveFromEog(eog, this.queues);
    this.state = intent.type === 'resolve' ? State.Resolved : State.Canceled;
    return intent;
  }

  /** Seconds spent in AwaitingResult with no stats block. */
  onCrashCheck(elapsedSecs) {
    if (this.state !== State.AwaitingResult) return null;
    if (elapsedSecs < this.crashTimeoutSecs) return null;
    this.state = State.Canceled;
    return cancel('client_crash');
  }

  onManualCancel() {
    if (!this.hasOpenPrediction()) return null;
    this.state = State.Canceled;
    return cancel('manual');
  }
}

/**
 * The resolve decision. Order matters:
 *  1. Remake first — a remake fires EndOfGame exactly like a real game.
 *  2. Queues we shouldn't have predicted → refund.
 *  3. Win/lose from the streamer's team. No player team → refund, never guess.
 */
export function resolveFromEog(eog, queues = DEFAULT_QUEUES) {
  if (eog.gameEndedInEarlySurrender) return cancel('remake');
  if (!allowsQueueType(eog.queueType ?? '', queues)) {
    return cancel(eog.queueType === 'ARAM' ? 'aram' : 'queue_disabled');
  }
  const mine = (eog.teams ?? []).find((t) => t.isPlayerTeam);
  if (!mine) return cancel('no_player_team');
  return resolve(mine.isWinningTeam ? 'win' : 'lose');
}

/** EOG-side queue filter. Unknown queue strings are allowed (fail open). */
export function allowsQueueType(queueType, queues = DEFAULT_QUEUES) {
  switch (queueType) {
    case 'ARAM': return queues.aram;
    case 'PRACTICETOOL': return queues.customs;
    case 'RANKED_SOLO_5x5': return queues.soloDuo;
    case 'RANKED_FLEX_SR': return queues.flex;
    case 'QUICKPLAY':
    case 'NORMAL':
    case 'GAME_SELECT_QUICKPLAY':
    case 'NORMAL_DRAFT':
    case 'NORMAL_BLIND':
      return queues.normals;
    default: return true;
  }
}

/**
 * Champ-select gate over /lol-gameflow/v1/session. Returns null to allow, or
 * a reason string to skip. Missing fields fail OPEN (a missed ranked game is
 * worse than one we later refund); allowsQueueType() is the backstop.
 */
export function queueGate(session, queues = DEFAULT_QUEUES) {
  const data = session?.gameData ?? {};
  const q = data.queue ?? {};

  if (data.isCustomGame === true && !queues.customs) return 'custom game';
  if (q.type === 'PRACTICETOOL' && !queues.customs) return 'practice tool';
  if (q.category === 'VersusAi' || q.category === 'PvE') return 'vs-AI / PvE queue';

  switch (q.id) {
    case 420: return queues.soloDuo ? null : 'solo/duo disabled';
    case 440: return queues.flex ? null : 'flex disabled';
    case 400: case 430: case 490: return queues.normals ? null : 'normals disabled';
    case 450: return queues.aram ? null : 'ARAM disabled';
    case 0: if (!queues.customs) return 'custom (queue id 0)'; break;
  }

  switch (q.gameMode) {
    case 'ARAM': return queues.aram ? null : 'ARAM disabled';
    case 'TFT': return 'TFT';
    case 'CHERRY': return 'Arena';
    case 'PRACTICETOOL': return queues.customs ? null : 'practice tool';
    default: return null;
  }
}

/**
 * On restart with a prediction persisted as open, decide what to do given the
 * client's current phase. Returns {adopt: state} or {intent, next}.
 */
export function reconcile(phase) {
  if (phase === 'ChampSelect') return { adopt: State.ChampSelect };
  if (LIVE.has(phase)) return { adopt: State.InGame };
  if (ENDING.has(phase)) return { adopt: State.AwaitingResult };
  // The game is gone and its stats are unreachable: refund, don't leave points locked.
  return { intent: cancel('stale_on_restart'), next: State.Canceled };
}
