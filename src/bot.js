// The bot: polls the League client, drives the state machine, and carries out
// its intents on Twitch. Everything it touches is injected, so a whole game
// can be simulated in tests with fakes.

import { PredictionMachine, State, queueGate, reconcile } from './machine.js';
import { isActivePredictionConflict, HelixError, winningOutcomeId } from './twitch.js';

export class Bot {
  /**
   * @param {object} o
   * @param {() => Promise<{port,password}|null>} o.discover  find the League client
   * @param {(creds) => {phase,session,eog}} o.connect         build an LCU client
   * @param {object} o.helix          Helix client (createPrediction/resolvePrediction/cancelPrediction)
   * @param {string} o.broadcasterId
   * @param {{load: () => object|null, save: (s) => void}} o.store  persisted state
   * @param {object} [o.config]       { title, windowSeconds, crashTimeoutSecs, queues }
   */
  constructor({ discover, connect, helix, broadcasterId, store, config = {}, log = console.log }) {
    Object.assign(this, { discover, connect, helix, broadcasterId, store, log });
    this.title = config.title ?? 'Will the streamer win this game?';
    this.windowSeconds = config.windowSeconds ?? 300;
    this.machine = new PredictionMachine({ queues: config.queues, crashTimeoutSecs: config.crashTimeoutSecs ?? 90 });

    const saved = store.load() ?? {};
    this.open = saved.open ?? null; // { id, outcomes } of OUR live prediction
    this.pending = saved.pending ?? []; // resolve/cancel calls not yet accepted by Twitch
    this.needsReconcile = Boolean(this.open);

    this.lcu = null;
    this.lastPhase = null;
    this.awaitingSince = null;
    this.retryCreate = false;
  }

  persist() {
    this.store.save({ open: this.open, pending: this.pending });
  }

  /** One polling step. Call every ~2 seconds. `now` is unix seconds. */
  async tick(now = Date.now() / 1000) {
    const retryCreate = this.retryCreate; // failed on an earlier tick, not this one
    const phase = await this.readPhase();
    if (phase !== null) {
      if (this.needsReconcile) {
        this.needsReconcile = false;
        await this.reconcileOnStart(phase);
        this.lastPhase = phase;
      } else if (phase !== this.lastPhase) {
        this.log(`[lol] phase: ${phase}`);
        this.lastPhase = phase;
        await this.onPhase(phase);
      }
    }

    if (this.machine.state === State.AwaitingResult) {
      this.awaitingSince ??= now;
      await this.tryResolveFromEog();
      if (this.machine.state === State.AwaitingResult) {
        await this.act(this.machine.onCrashCheck(now - this.awaitingSince));
      }
    } else {
      this.awaitingSince = null;
    }

    if (retryCreate && this.retryCreate && this.machine.state === State.ChampSelect && !this.open) {
      await this.doCreate();
    }
    await this.flushPending();
  }

  /** Current phase, or null when it can't be read this tick. */
  async readPhase() {
    if (!this.lcu) {
      const creds = await this.discover();
      if (!creds) {
        // Client process is gone. If a game was live, tell the machine so the
        // crash timeout can refund instead of leaving points locked forever.
        if (this.lastPhase !== null && this.lastPhase !== 'None') {
          this.log('[lol] League client closed');
          return 'None';
        }
        // At startup with a leftover prediction we wait for the client rather
        // than refund: the streamer may be about to reconnect into that game.
        return null;
      }
      this.lcu = this.connect(creds);
      this.log(`[lol] connected to League client on port ${creds.port}`);
    }
    try {
      return await this.lcu.phase();
    } catch (e) {
      // Blip or the client restarted with new credentials: rediscover next tick.
      this.log(`[lol] lost connection to the client (${e.message})`);
      this.lcu = null;
      return null;
    }
  }

  async onPhase(phase) {
    if (phase === 'ChampSelect' && this.lcu) {
      try {
        const reason = queueGate(await this.lcu.session(), this.machine.queues);
        if (reason) {
          this.log(`[bot] no prediction for this game: ${reason}`);
          return; // never arm the machine for this game
        }
      } catch (e) {
        this.log(`[bot] queue info unavailable, creating anyway (${e.message})`);
      }
    }
    await this.act(this.machine.onPhase(phase));
    if (this.machine.state === State.AwaitingResult) await this.tryResolveFromEog();
  }

  async tryResolveFromEog() {
    if (!this.lcu) return;
    try {
      await this.act(this.machine.onEog(await this.lcu.eog()));
    } catch {
      // Not ready yet; the next tick retries until the crash timeout.
    }
  }

  async reconcileOnStart(phase) {
    const d = reconcile(phase);
    this.log(`[bot] found a prediction left open from last run; client phase is ${phase}`);
    if (d.adopt) {
      this.machine.state = d.adopt;
    } else {
      this.machine.state = State.Idle; // nothing to track; just refund it
      await this.act(d.intent);
    }
  }

  async act(intent) {
    if (!intent) return;
    if (intent.type === 'create') {
      if (this.open) {
        // A previous game never produced a result — refund it before the new one.
        this.queueEnd({ kind: 'cancel', id: this.open.id, reason: 'superseded' });
      }
      await this.doCreate();
    } else if (intent.type === 'resolve') {
      if (!this.open) return;
      this.queueEnd({
        kind: 'resolve',
        id: this.open.id,
        winningOutcomeId: winningOutcomeId(this.open.outcomes, intent.outcome),
        outcome: intent.outcome,
      });
    } else if (intent.type === 'cancel') {
      if (!this.open) return; // e.g. dodge before the create ever succeeded
      this.queueEnd({ kind: 'cancel', id: this.open.id, reason: intent.reason });
    }
  }

  queueEnd(job) {
    this.pending.push(job);
    this.open = null;
    this.persist();
  }

  async doCreate() {
    this.retryCreate = false;
    try {
      const p = await this.helix.createPrediction({
        broadcasterId: this.broadcasterId,
        title: this.title,
        windowSeconds: this.windowSeconds,
      });
      this.open = p;
      this.persist();
      this.machine.onCreateResult('created');
      this.log(`[twitch] prediction opened (${this.windowSeconds}s to bet)`);
    } catch (e) {
      if (isActivePredictionConflict(e)) {
        this.machine.onCreateResult('conflict');
        this.log('[twitch] a prediction is already running on the channel — skipping this game');
      } else {
        this.machine.onCreateResult('failed');
        this.retryCreate = true;
        this.log(`[twitch] create failed, will retry: ${e.message}`);
      }
    }
  }

  async flushPending() {
    if (this.pending.length === 0) return;
    const left = [];
    for (const job of this.pending) {
      try {
        if (job.kind === 'resolve') {
          await this.helix.resolvePrediction({ broadcasterId: this.broadcasterId, id: job.id, winningOutcomeId: job.winningOutcomeId });
          this.log(`[twitch] prediction resolved: ${job.outcome.toUpperCase()}`);
        } else {
          await this.helix.cancelPrediction({ broadcasterId: this.broadcasterId, id: job.id });
          this.log(`[twitch] prediction canceled, points refunded (${job.reason})`);
        }
      } catch (e) {
        // 400/404: it was already ended (e.g. by hand on Twitch). Nothing left to do.
        if (e instanceof HelixError && (e.status === 400 || e.status === 404)) {
          this.log(`[twitch] prediction was already ended elsewhere (${e.status})`);
        } else {
          left.push(job);
          this.log(`[twitch] ${job.kind} failed, will retry: ${e.message}`);
        }
      }
    }
    this.pending = left;
    this.persist();
  }

  /** Streamer typed `cancel`: refund the current prediction. */
  async manualCancel() {
    if (!this.open) {
      this.log('[bot] no prediction of ours is open');
      return;
    }
    this.machine.onManualCancel();
    this.needsReconcile = false;
    this.queueEnd({ kind: 'cancel', id: this.open.id, reason: 'manual' });
    await this.flushPending();
  }
}
