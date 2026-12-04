/**
 * Session store — WS coordinator + turn send/stop orchestration.
 *
 * Single WS owner rule: in the interface app ONLY this store registers
 * WebSocketService's handlers, uses its send surface and calls `connect()`.
 * Drift routing itself lives in `utils/driftDispatcher.ts` (see `init()`
 * below) — this store no longer inspects WS payload shapes at all.
 *
 * Busy/working state for every thread lives as a DOM attribute
 * (`data-working`, see `utils/turnDom.ts`) rather than a store-held record.
 * Threads never block one another. A reply sent while its thread works is
 * kept by the server, which opens its turn when the thread frees (see
 * `usePendingStore`).
 */
import { defineStore } from 'pinia';
import type { DelegateRef, WsPushEvent } from '@chalie/shared';
import { AuthError, ConfigType, getWebSocket, HttpError, useAsksStore } from '@chalie/shared';
import { extractText } from '../composables/useMarkup';
import { conversation as convoApi } from '../api/conversation';
import { dispatchDrift, refetchDelegate, registerSessionHooks } from '../utils/driftDispatcher';
import { reconcileCancelledTurn } from '../utils/cancelReconcile';
import { clearDelegateFeeds, clearLiveTurn } from '../utils/liveActTrail';
import { blockSpeechText } from '../utils/speech';
import { clearSendEcho, mountSendEcho } from '../utils/sendEcho';
import { showToast } from '../utils/toast';
import {
  getTurnEl,
  isTurnWorking,
  liveWorkingKeys,
  nextTicket,
  resolveScopeContainer,
  setTurnDone,
  setTurnWorking,
  upsertTurnToSurfaces,
} from '../utils/turnDom';
import { usePendingStore } from './pending';
import { useNotificationsStore } from './notifications';
import { registerPanelView, useBrowserStore } from './browser';
import { useVoiceTranscriptsStore } from './voiceTranscripts';
import { useAgentsStore } from './agents';

/** Guard: init() must be idempotent (HMR / Vue StrictMode). */
let _initialized = false;

const FILE_PLACEHOLDER = '[File attached]';

/** Rename failures. `RENAME_REFUSED` answers the backend's 422 for a name over
 *  its limit; empty names are never sent. */
const RENAME_FAILED = "Couldn't rename the thread.";
const RENAME_REFUSED = 'That name is too long. Try a shorter one.';

/** The last archive, restore or project-change failure shown, so the next
 *  accepted change clears it. */
let _changeRefusal = '';

export const useSessionStore = defineStore('session', {
  state: () => ({
    /** `type:turnId` keys that were in flight when the WS dropped. The
     *  disconnect handler clears every visual `data-working` marker — the
     *  same marker `_reconcileWorking` would otherwise scan — so what was
     *  working MUST be remembered here or nothing gets reconciled on
     *  reconnect (spinner restore / offline-settle would both
     *  silently die). */
    _offlineWorking: new Set<string>(),

    /** `type:turnId` keys of turns showing a running subagent when the WS
     *  dropped. The drop clears the subagents' live run state, and a subagent
     *  that ends behind the dead socket sends no frame anyone receives, so
     *  these turns are re-read on reconnect for their calls' `working` to
     *  decide again. Kept apart from `_offlineWorking`: such a turn may be
     *  settled, so it has nothing to settle. */
    _offlineSubtaskTurns: new Set<string>(),

    /** Turn-level provider/quota error, surfaced as a closable toast above the
     *  input dock. Null when there is nothing to show. */
    errorMessage: null as string | null,

    historyLoading: false,
    /** True while a deep-link thread fetch is in-flight (drives the panel
     *  spinner on first open of a thread outside the loaded pages). */
    threadExpanding: false,

    /** turn_id of the open thread, or null on the thread list. The open
     *  thread takes over the main area; its back control returns to the list. */
    panelThreadId: null as number | null,

    /** ConfigType of the thread currently open in the panel (default user). */
    panelType: ConfigType.USER as string,

    /** The open thread's heading, as its panel last read it off the block. Kept
     *  here because a subagent's pop-out opens OVER that thread, in another
     *  component, and names its parent with this. */
    panelTitle: '',

    /** The delegate (subagent) turn shown in the pop-out, or null. A pop-out is
     *  an overlay: it opens OVER the thread it came from, which stays open and
     *  keeps its own `panelThreadId`/`panelType` underneath. */
    panelDelegate: null as DelegateRef | null,

    /** The pop-out's heading for `panelDelegate`: the one-line summary of the
     *  call that started it, or empty to name it by its subagent. */
    panelDelegateTitle: '',

    /** True while the thread list shows the archived threads instead of the rest. */
    listArchived: false,

    /** How many threads are archived, for the Archived tab's label. */
    archivedCount: 0,

    /** True while the thread-search overlay is open (Cmd/Ctrl-K or the top-bar
     *  search button). The overlay self-fetches; this is pure open/close state. */
    searchOpen: false,

    /** True while the scheduler dock is open. */
    schedulerDockOpen: false,

    /** Registered auth-failure callback (set by App bootstrap). */
    _onAuthFailure: null as (() => void) | null,

    /**
     * Registered history-load callback (set by ConversationFeed.vue —
     * D17: the pagination cursor is UI-local, this store only owns the
     * shared `historyLoading` flag + the AuthError handling around it).
     */
    _loadRecentCallback: null as (() => Promise<void>) | null,
  }),

  getters: {
    /** A thread is open in place of the thread list. A subagent's transcript is
     *  not: its pop-out is an overlay, so what is underneath — the list, or the
     *  thread that spawned it — stays open and in view behind it. */
    threadOpen: (state): boolean => state.panelThreadId != null,
  },

  actions: {
    /** Wire the WebSocket singleton and connect. Idempotent (HMR / StrictMode). */
    init(): void {
      if (_initialized) return;
      _initialized = true;

      const ws = getWebSocket();

      registerSessionHooks({
        getPanelThreadId: () => this.panelThreadId,
        getPanelType: () => this.panelType,
        setErrorMessage: (message) => { this.errorMessage = message; },
        finishTurn: (turnId, type) => this._finishTurn(turnId, type),
      });
      registerPanelView(() => ({ turnId: this.panelThreadId, type: this.panelType }));

      ws.onConnect(() => {
        void this._reconcileWorking();
        void this._refreshRunningSubagents();
        // The Activity drawer's agents: re-read in full on every connect,
        // then kept current by the agent_changed frame.
        void useAgentsStore().refresh();
        // And every thread's waiting rows, on every type — a reply's into
        // any thread, a schedule's fire: a message that queued
        // behind the dead socket — or before this client's first read, on
        // another device — changed the queue without a frame this client
        // received. The frame-driven refreshes (utils/driftDispatcher.ts)
        // cover live changes only; a connect is the catch-up for everything
        // else, first load and reconnect alike (the WS service fires this on
        // every open, the very first connection included — WebSocketService's
        // onopen).
        for (const type of Object.values(ConfigType)) void usePendingStore().refresh(type);
        // Open asks outlive the socket (the backend keeps waiting; the WS
        // frame was only the visual trigger) — re-read them on every connect,
        // first load and reconnect alike, so a reload or a drop brings them
        // back instead of parking the turn for ever. Then the browser's tabs,
        // read after the asks so a hand-off that came behind the dead socket
        // still opens the panel on its tab.
        void useAsksStore()
          .refreshOpen()
          .then(() => useBrowserStore().refresh());
        // An open delegate panel froze with the socket and lost its live pills
        // on disconnect, and only a frame for its turn would re-read it.
        const delegate = this.panelDelegate;
        if (delegate) void refetchDelegate(delegate.turn_id, delegate.channel);
      });

      ws.onDisconnect(() => {
        // A mid-turn drop strands spinners: the terminal `turn_execution` frame
        // lands on the dead socket and is never resent. Snapshot what was in
        // flight FIRST (liveWorkingKeys covers turns whose 'working' frame
        // arrived before any element rendered), THEN clear the transient
        // visual state so nothing hangs — `_reconcileWorking` walks the
        // snapshot on reconnect and either restores the spinner (backend
        // still genuinely mid-turn — `working` is a server-derived field,
        // see ConversationTurnBlock) or settles it via `_finishTurn`.
        for (const key of liveWorkingKeys()) this._offlineWorking.add(key);
        for (const el of Array.from(document.querySelectorAll<HTMLElement>('[data-working][data-turn-id]'))) {
          const turnId = Number(el.getAttribute('data-turn-id'));
          const type = el.getAttribute('data-type') ?? ConfigType.USER;
          if (!Number.isNaN(turnId)) this._offlineWorking.add(`${type}:${turnId}`);
        }
        for (const key of this._offlineWorking) {
          const idx = key.indexOf(':');
          const type = key.slice(0, idx);
          const turnId = Number(key.slice(idx + 1));
          setTurnWorking(turnId, type, false);
        }
        // A delegate's terminal frame is lost the same way — drop its pills
        // and timers now; reconnect re-reads the delegate panel, if open, and
        // every turn whose running subagents the clear below leaves to a stale
        // read. Read BEFORE the clear, which can hide a subagent that still runs.
        for (const el of Array.from(document.querySelectorAll<HTMLElement>('[data-subtasks-running][data-turn-id][data-type]'))) {
          this._offlineSubtaskTurns.add(`${el.getAttribute('data-type')}:${el.getAttribute('data-turn-id')}`);
        }
        clearDelegateFeeds();
        // So is speech's: a 'pending' speaker button would stay dead.
        useVoiceTranscriptsStore().forgetPending();
      });

      ws.onDrift((data: WsPushEvent) => {
        dispatchDrift(data);
      });

      ws.connect();
    },

    /** Register an auth-failure callback (called by App bootstrap). */
    onAuthFailure(cb: () => void): void {
      this._onAuthFailure = cb;
    },

    /**
     * Reconcile every turn that was in flight when the WS dropped against
     * the backend after reconnect. Walks the `_offlineWorking` snapshot the
     * disconnect handler recorded — NOT the DOM: the disconnect handler
     * already cleared every `data-working` marker, so a DOM scan here would
     * find nothing. Re-fetches each candidate turn straight off the REST API
     * (the DOM contract's sole data source — no client-side cache to
     * consult) and either restores its spinner (backend still genuinely
     * mid-turn — `working` is a server-derived field, see
     * ConversationTurnBlock) or settles it: marks `data-done` (D16, unless
     * the panel has it open) and hands off to `_finishTurn` for the
     * offline-settle bookkeeping the live WS settle path would otherwise
     * have done.
     */
    async _reconcileWorking(): Promise<void> {
      for (const key of Array.from(this._offlineWorking)) {
        const idx = key.indexOf(':');
        const type = key.slice(0, idx);
        const turnId = Number(key.slice(idx + 1));

        let block;
        // Ticketed even though only a settled block is applied below: its mark
        // stops a refetch sent before the drop, still answering, from landing
        // on top of it (see turnDom's `UpsertOptions.ticket`).
        const ticket = nextTicket();
        try {
          block = await convoApi.thread(turnId, type);
        } catch {
          continue; // best-effort; key stays snapshotted, retried on the next reconnect
        }
        this._offlineWorking.delete(key);
        if (block.working) {
          setTurnWorking(turnId, type, true);
        } else {
          // Render the settled turn's real content. The outage swallowed this
          // turn's `updated`/`completed` frames (fire-and-forget, no replay),
          // so nothing else ever upserts it — without this the user + reply
          // rows never appear, and any send echo mounted for this scope has no
          // terminal clear path and ghosts forever (the land hook fired here
          // clears it).
          upsertTurnToSurfaces(block, type, { ticket });
          // D16 gate is the FULL (turn_id, type) pair — turn_id alone is only
          // unique per channel, so a same-id turn in a different channel must
          // not be treated as the one open in the panel.
          if (turnId !== this.panelThreadId || type !== this.panelType) setTurnDone(turnId, type, true);
          void this._finishTurn(turnId, type);
        }
      }
    },

    /**
     * Re-read every turn that showed a running subagent when the WS dropped
     * (the `_offlineSubtaskTurns` snapshot). The drop cleared the subagents'
     * live run state, so each turn now answers from the chips of its last read
     * — and the call of a subagent that ended during the outage would still
     * read as running until a page reload. A fresh read's chips decide again;
     * any later frame still wins over them.
     */
    async _refreshRunningSubagents(): Promise<void> {
      for (const key of Array.from(this._offlineSubtaskTurns)) {
        const idx = key.indexOf(':');
        const type = key.slice(0, idx);
        const turnId = Number(key.slice(idx + 1));
        const ticket = nextTicket(); // a read sent before the drop must not land on top
        let block;
        try {
          block = await convoApi.thread(turnId, type);
        } catch (err) {
          console.warn('[Session] Running-subagent re-read failed for', key, '— retried on the next reconnect:', err);
          continue;
        }
        this._offlineSubtaskTurns.delete(key);
        upsertTurnToSurfaces(block, type, { ticket });
      }
    },

    /**
     * Send a user turn. The REAL user bubble still renders only from the API —
     * the `turn_execution` working refetch and the `updated` broadcast signal
     * remain the sole path for actual turn content (no optimistic write to any
     * store). A reply first mounts a transient, DOM-only echo of the submitted
     * text in its open thread (`utils/sendEcho.ts`) so the first paint after
     * submit is never empty — cleared the moment real content lands, the
     * dispatch fails (`_onSendFailure`), or the turn is interrupted
     * (`requestStop`).
     *
     * A reply into an idle thread opens its turn. A reply into a busy thread
     * waits server-side, merged with any message already waiting there, and
     * opens its turn when the thread frees: the pending store shows it at the
     * bottom of the thread, and it replaces the echo. A send with no
     * `threadId` starts a new thread, which has no row to echo into until its
     * first refetch lands, so a toast confirms it instead.
     */
    async sendMessage(
      text: string,
      files: File[] = [],
      threadId: number | null = null,
      type: string = ConfigType.USER,
    ): Promise<void> {
      if (!text && !files.length) return;
      const body = text || FILE_PLACEHOLDER;
      if (threadId != null) mountSendEcho(body, threadId, type, files);
      const onFailure = (m: string): void => this._onSendFailure(m, threadId, type);
      const result = await getWebSocket().send(body, onFailure, files, threadId, type);
      if (threadId == null) {
        if (!result) return;
        this.listArchived = false; // the new thread files with the rest
        showToast('New thread started.');
        return;
      }
      if (result?.queued) {
        // The server kept it for the thread's next turn: show it as the
        // thread's waiting row, then drop the echo it replaces.
        await usePendingStore().refresh(type);
        clearSendEcho(threadId, type);
      }
    },

    /** A local send failure (offline / POST rejected) — no signal will ever
     *  arrive for a turn that never got created; clear its echo
     *  and surface the message. */
    _onSendFailure(message: string, threadId: number | null, type: string): void {
      if (threadId != null) clearSendEcho(threadId, type);
      this.errorMessage = message;
    },

    /** Settle bookkeeping for a completed/crashed/offline-settled turn.
     *  `data-done` itself is already stamped by the caller (D16, see
     *  `driftDispatcher`'s turn_execution branch and `_reconcileWorking`
     *  above) — this only fires an OS notification for the
     *  final reply when the tab is unfocused.
     *  Identical for every type — only the dock the settled thread lives in
     *  differs. */
    async _finishTurn(turnId: number, type: string = ConfigType.USER): Promise<void> {
      if (!document.hasFocus()) {
        // Fetched ONCE, here, for the notification — deliberately NOT read
        // off the DOM: the DOM copy is written by a SEPARATE, unawaited
        // `updated`-signal refetch and may not exist at all for a turn no
        // surface renders (a critic HIGH in S4).
        try {
          const block = await convoApi.thread(turnId, type);
          const t = blockSpeechText(block);
          if (t) this._notifyBackground(t);
        } catch {
          // Best-effort — no notification if the fetch fails.
        }
      }
    },

    /**
     * Stop + undo the in-flight turn whose turn_id is `target`. Emits
     * 'session:turn-interrupted' so InputDock can restore the textarea —
     * only for a message the cancel removes from the transcript.
     * `type` (default user) names the owning thread's ProcessorConfig —
     * DELETE resolves the channel from it server-side, and turn_id alone is
     * only unique per channel, so a non-user thread's stop must carry its
     * own type through. `dockScope` (D6) is the dock's own identity — null
     * for the thread list's composer, the thread's turn_id for a thread's
     * dock — read by the caller off the DOM's `data-dock-scope` marker (see
     * ThreadPanel.vue). `restoreText` is the exact text to hand back to that dock,
     * likewise read by the caller off the DOM (`data-user-text`, see
     * UserBubble.vue / turnDom's `lastUserText`) before this call.
     *
     * A delegate (subagent) turn is addressed by its DelegateRef instead of a
     * turn_id. It has no type, dock or send echo, and turnDom keeps no
     * working marker for it, so `type`/`dockScope`/`restoreText` don't apply
     * and nothing is undone: once the server accepts its DELETE, its stop is
     * the same live-trail clear and a forced re-read of its post-cancel block
     * — the read its WS 'cancelled' frame triggers too. Its stop control
     * renders only while its block is working; a late click gets
     * `no_active_turn`.
     *
     * Nothing changes until the server accepts the stop: a refused or failed
     * DELETE surfaces in the dock's error banner and leaves the turn running,
     * its stop control in place for a retry — unless a re-read finds the turn
     * already ended, in which case only the answer was lost and the stop goes
     * on as accepted (see `_stoppedAnyway`). The DELETE only stamps the turn's
     * row server-side, so the wait is a single round-trip.
     */
    async requestStop(
      target: number | DelegateRef | null = null,
      type: string = ConfigType.USER,
      dockScope: number | null = null,
      restoreText: string = '',
    ): Promise<void> {
      if (target != null && typeof target === 'object') {
        if (!(await this._stop(target, type, "Couldn't stop the subagent. Try again."))) return;
        clearLiveTurn(target.channel, target.turn_id);
        await refetchDelegate(target.turn_id, target.channel, { force: true });
        return;
      }

      // D6: confirm the turn is genuinely still in flight (per the DOM's own
      // data-working marker) before firing the DELETE — a stale/late click
      // could otherwise target an already-settled turn.
      const stopId = target != null && isTurnWorking(target, type) ? target : null;

      // Hand the text back only when the cancel takes its row out of the
      // transcript — the turn's trailing user rows nothing has answered or
      // joined after (TurnView marks them `data-dropped-on-cancel`). A joined
      // message, or one the turn already answered, stays and must not be
      // offered for sending a second time. Read off the dock's copy before
      // the stop is sent: the DELETE fires the WS 'cancelled' frame before it
      // answers, and that frame's refetch redraws the copy without those
      // rows. With no copy to read, hand it back as before rather than risk
      // losing it.
      const dock = dockScope != null ? resolveScopeContainer(dockScope, type) : null;
      const copy = target != null && dock ? getTurnEl(target, type, dock) : null;
      const handBack = copy == null || copy.querySelector('[data-dropped-on-cancel]') != null;

      if (stopId != null && !(await this._stop(stopId, type, "Couldn't stop and undo. Try again."))) return;

      const text = restoreText === FILE_PLACEHOLDER ? '' : restoreText;

      // The CONTENT refetch runs only after the DELETE: the backend only
      // strips a cancelled turn's orphan user row once cancel() has
      // committed, so a fetch racing ahead of it can force-upsert stale
      // pre-cancel content that nothing corrects if the WS 'cancelled' frame
      // is dropped.
      if (stopId != null) {
        setTurnWorking(stopId, type, false);
        clearLiveTurn(type, stopId);
      }

      if (handBack) {
        document.dispatchEvent(
          new CustomEvent('session:turn-interrupted', { detail: { text, turnId: dockScope } }),
        );
      }
      // A cancelled/failed dispatch must never leave a ghost echo
      // bubble behind; dockScope is this dock's own scope identity, the same
      // one `sendMessage` mounted the echo under.
      if (dockScope != null) clearSendEcho(dockScope, type);

      if (stopId != null) {
        // Post-DELETE, the fetch reads authoritative post-cancel state — and
        // dedupes (same in-flight cache) with whatever reconcile a WS
        // 'cancelled' frame may have kicked off during the round-trip.
        await reconcileCancelledTurn(stopId, type);
      }
    },

    /** Send the stop's DELETE. True once the server accepted it — a stop or a
     *  `no_active_turn` ack, or a failed DELETE after which the turn is found
     *  no longer working — which also takes down this stop's own earlier
     *  failure, so a successful retry leaves no stale banner; otherwise logs
     *  it, shows `failure` in the dock's error banner and returns false. */
    async _stop(target: number | DelegateRef, type: string, failure: string): Promise<boolean> {
      try {
        await convoApi.stop(target, type);
      } catch (err) {
        console.error('[Session] Stop failed:', err);
        if (!(await this._stoppedAnyway(target, type))) {
          this.errorMessage = failure;
          return false;
        }
      }
      if (this.errorMessage === failure) this.errorMessage = null;
      return true;
    },

    /** Whether a stop whose DELETE failed went through anyway. The server
     *  commits the cancel and sends its 'cancelled' frame before it answers,
     *  so a lost answer can hide a stop that happened — and that frame has
     *  already taken the stop control away, leaving nothing to retry. Re-reads
     *  the turn: no longer working counts as accepted, as `no_active_turn`
     *  does. Still working, or a read that fails too, stays a failure, so a
     *  refused stop is still reported and keeps its control. Only decides —
     *  the reconcile after an accepted stop is what renders the turn. */
    async _stoppedAnyway(target: number | DelegateRef, type: string): Promise<boolean> {
      try {
        const block = typeof target === 'number'
          ? await convoApi.thread(target, type)
          : await convoApi.delegateThread(target.turn_id, target.channel);
        return !block.working;
      } catch (err) {
        console.error('[Session] Stop re-read failed:', err);
        return false;
      }
    },

    /**
     * D17 — the pagination cursor (offset/hasMore) is UI-local, owned by
     * ConversationFeed.vue's own `_loadRecent` callback (registered via
     * `registerHistoryLoader`); this store keeps only what's genuinely
     * shared: the `historyLoading` flag (also gates scroll-pagination) and
     * the AuthError handling around it. Smaller diff
     * than moving `historyLoading` itself out — every other consumer
     * (InputDock, PresenceBar) reads it off this store already.
     */
    async loadRecentConversation(): Promise<void> {
      if (!this._loadRecentCallback || this.historyLoading) return;
      this.historyLoading = true;

      try {
        await this._loadRecentCallback();
      } catch (err) {
        if (err instanceof AuthError) {
          this._onAuthFailure?.();
        } else {
          console.error('[Session] Failed to load thread list:', err);
        }
      } finally {
        this.historyLoading = false;
      }
    },

    /** Register the feed's history-load callback (called once, on mount). */
    registerHistoryLoader(cb: () => Promise<void>): void {
      this._loadRecentCallback = cb;
    },

    /**
     * Open a thread in the slide-over panel. ThreadPanel.vue owns the actual
     * fetch + surface upsert (it watches panelThreadId/panelType) — this just
     * sets identity and clears the standing "done" marker (D16). `type` has
     * no default: turn_id is only unique PER TYPE, so every caller must name
     * its channel explicitly rather than risk an implicit `user` guess.
     */
    openThreadPanel(turnId: number, type: string): void {
      this.panelDelegate = null;
      this.panelDelegateTitle = '';
      this.panelTitle = ''; // the new thread's heading arrives with its block
      this.panelThreadId = turnId;
      this.panelType = type;
      setTurnDone(turnId, type, false);
      // And on the server, so it stays read after a reload and on every
      // other device. A failed mark must not fail the open; it is logged.
      void convoApi.markThreadRead(turnId, type).catch((err: unknown) => {
        console.warn('[Session] Marking thread read failed:', turnId, type, err);
      });
    },

    /**
     * Open a delegate (subagent) transcript in the side pop-out to watch (and,
     * while it runs, stop). The pop-out is an OVERLAY: whatever is open stays
     * open under it — the thread that spawned it keeps its panelThreadId/
     * panelType, the home list stays the home list — so closing the pop-out
     * returns to exactly what was underneath. ThreadPanel.vue watches
     * panelDelegate and owns the fetch; a delegate turn has no type and no
     * done marker. `title` heads the pop-out — the one-line summary of the
     * call that started the subagent, when the caller holds it.
     */
    openDelegatePanel(ref: DelegateRef, title = ''): void {
      this.panelDelegateTitle = title;
      this.panelDelegate = { channel: ref.channel, turn_id: ref.turn_id };
    },

    /** Close ONLY the subagent pop-out, leaving the thread (or the list) that
     *  was open underneath exactly as it was. */
    closeDelegatePanel(): void {
      this.panelDelegate = null;
      this.panelDelegateTitle = '';
    },

    /** Close the thread panel — and with it the subagent pop-out above it. */
    closeThreadPanel(): void {
      this.panelThreadId = null;
      this.panelTitle = '';
      this.panelDelegate = null;
      this.panelDelegateTitle = '';
    },

    /** Show the archived threads (true) or the rest (false) in the thread list. */
    showList(archived: boolean): void {
      this.listArchived = archived;
    },

    /** Re-read how many threads are archived, for the Archived tab's label. */
    async refreshArchivedCount(): Promise<void> {
      try {
        this.archivedCount = (await convoApi.threads(1, 0, undefined, ConfigType.USER, true)).total;
      } catch (err) {
        console.warn('[Session] Archived count read failed — the last one stays:', err);
      }
    },

    /**
     * Archive a thread — hide it from the list — or restore it. Archiving the
     * open thread returns to the list, and offers Undo; restoring keeps an open
     * thread open. A working thread is never archived: the backend refuses it
     * (see `_fileThread`), so the toast only ever follows an accepted change.
     */
    async setThreadArchived(turnId: number, type: string, archived: boolean): Promise<void> {
      if (!(await this._fileThread(turnId, type, archived))) return;
      if (!archived) {
        showToast('Restored to your threads.', undefined, 4500);
        return;
      }
      if (turnId === this.panelThreadId && type === this.panelType) {
        this.closeThreadPanel();
        this.listArchived = false;
      }
      showToast('Thread archived.', () => void this._fileThread(turnId, type, false), 4500);
    },

    /** Send one archive change, then re-read the thread so every surface
     *  showing it files it afresh. False, with the dock's error banner up,
     *  when the change was refused. */
    async _fileThread(turnId: number, type: string, archived: boolean): Promise<boolean> {
      const failure = archived ? "Couldn't archive the thread." : "Couldn't restore the thread.";
      try {
        await convoApi.archive(turnId, archived, type);
      } catch (err) {
        console.error('[Session] Archive change failed:', err);
        // A working thread is refused with 409 and the backend's reason.
        _changeRefusal = err instanceof HttpError && err.status === 409 && err.error ? err.error : failure;
        this.errorMessage = _changeRefusal;
        return false;
      }
      if (this.errorMessage === _changeRefusal) this.errorMessage = null;
      void this.refreshArchivedCount();
      await this._rereadThread(turnId, type);
      return true;
    },

    /**
     * File a thread under a project, or (null) leave it uncategorised. False,
     * with the dock's error banner up, when the change was refused: an unknown
     * project is a 422 and an archived thread a 409, both with the backend's
     * reason.
     */
    async setThreadProject(turnId: number, type: string, projectId: number | null): Promise<boolean> {
      const failure = "Couldn't move the thread.";
      try {
        await convoApi.setProject(turnId, projectId, type);
      } catch (err) {
        console.error('[Session] Project change failed:', err);
        _changeRefusal = err instanceof HttpError && err.error ? err.error : failure;
        this.errorMessage = _changeRefusal;
        return false;
      }
      if (this.errorMessage === _changeRefusal) this.errorMessage = null;
      await this._rereadThread(turnId, type);
      return true;
    },

    /** Give a thread a name of the user's own. False, with the dock's error
     *  banner up, when the name was refused. */
    async renameThread(turnId: number, type: string, name: string): Promise<boolean> {
      try {
        await convoApi.rename(turnId, name, type);
      } catch (err) {
        console.error('[Session] Rename failed:', err);
        this.errorMessage = err instanceof HttpError && err.status === 422 ? RENAME_REFUSED : RENAME_FAILED;
        return false;
      }
      if (this.errorMessage === RENAME_FAILED || this.errorMessage === RENAME_REFUSED) this.errorMessage = null;
      await this._rereadThread(turnId, type);
      return true;
    },

    /** Give up a rename's error banner — called when the panel leaves the edit
     *  (Escape, or closing). Clears only what a rename set: any other turn
     *  error still stands and keeps its claim on the banner. */
    dismissRenameError(): void {
      if (this.errorMessage === RENAME_FAILED || this.errorMessage === RENAME_REFUSED) this.errorMessage = null;
    },

    /** Re-read a thread after a change to it, so every surface showing it
     *  renders it afresh. */
    async _rereadThread(turnId: number, type: string): Promise<void> {
      const ticket = nextTicket();
      try {
        upsertTurnToSurfaces(await convoApi.thread(turnId, type), type, { ticket });
      } catch (err) {
        console.warn('[Session] Re-read after a thread change failed — the list catches up on its next read:', err);
      }
    },

    /** Open / close the thread-search overlay. */
    openSearch(): void {
      this.searchOpen = true;
    },
    closeSearch(): void {
      this.searchOpen = false;
    },

    /** Open / close the scheduler dock. */
    openSchedulerDock(): void {
      this.schedulerDockOpen = true;
    },
    closeSchedulerDock(): void {
      this.schedulerDockOpen = false;
    },

    /** Fire a background notification when the tab is not focused. */
    _notifyBackground(content: string): void {
      if (document.hasFocus()) return;
      const plain = extractText(content);
      if (plain) useNotificationsStore().pushBackground(plain);
    },
  },
});
