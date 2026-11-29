// @vitest-environment happy-dom
/**
 * Session store — feature specs for the DOM-held busy contract (D3): no lane
 * model, no `isSending` flag. Busy/working state for every independent
 * conversation surface (the main spine + each open thread) is derived from
 * the DOM (`utils/turnDom.ts`'s `data-working` attribute + its live-signal
 * bookkeeping), not a store-held record.
 *
 * Real DOM (happy-dom — the project's established Vue-mounting environment,
 * see turnDom.spec.ts), real Pinia, real turnDom module. Only the
 * WS/network boundary is mocked: `getWebSocket` (send/abort are the only
 * stubbed calls, per convention),
 * `getHost`, and the REST `conversation` API
 * (`api/conversation.ts`) — the actual `fetch`/XHR transport this app would
 * otherwise hit.
 *
 * The session store and turnDom both carry module-level singleton
 * state, so each test re-imports a fresh module graph via
 * `vi.resetModules()` (the pattern established by `utils/turnDom.spec.ts`) —
 * otherwise a surface/turn registered in one test would leak into the next.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises } from '@vue/test-utils';
import { h } from 'vue';
import type { Component } from 'vue';

// ── The WS/network boundary — the only thing this spec mocks. `getWebSocket`
// captures whatever onConnect/onDisconnect callbacks `session.init()`
// registers so reconnect tests can fire them directly, the same way the real
// WebSocketService would invoke them on an actual drop/restore.
const { fakeWs, sendMock, wsCallbacks } = vi.hoisted(() => {
  const sendMock = vi.fn();
  const wsCallbacks: { onConnect: () => void; onDisconnect: () => void } = {
    onConnect: () => { /* replaced by session.init() */ },
    onDisconnect: () => { /* replaced by session.init() */ },
  };
  return {
    sendMock,
    wsCallbacks,
    fakeWs: {
      send: sendMock,
      onConnect: (cb: () => void) => { wsCallbacks.onConnect = cb; },
      onDisconnect: (cb: () => void) => { wsCallbacks.onDisconnect = cb; },
      onDrift: () => { /* not under test */ },
      connect: () => { /* not under test */ },
    },
  };
});

vi.mock('@chalie/shared', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@chalie/shared')>()),
  getWebSocket: () => fakeWs,
  getHost: () => '',
}));

// The REST boundary `_reconcileWorking`/`reconcileCancelledTurn`/`_finishTurn`
// hit (via api/conversation's `thread()`) — mocked at the network edge only,
// per the boundary rule (everything downstream of the response, including
// the real turnDom/liveActTrail DOM effects, runs unmocked).
const threadMock = vi.fn();
// The stop's DELETE (`requestStop`), at the same edge.
const stopMock = vi.fn();
// The waiting-message read a queued send triggers, at the same edge.
const queueMock = vi.fn();
vi.mock('../api/conversation', () => ({
  conversation: {
    thread: (...args: unknown[]) => threadMock(...args),
    stop: (...args: unknown[]) => stopMock(...args),
    queue: (...args: unknown[]) => queueMock(...args),
    threads: vi.fn(),
    batch: vi.fn(),
  },
}));

// The open-asks listing every connect re-reads, served at the `fetch` edge:
// `GET /api/asks/open` answers with `openAsks` and counts each read.
let openAsks: object[] = [];
let asksReads = 0;
async function fakeFetch(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
  if ((init?.method ?? 'GET') === 'GET' && String(input) === '/api/asks/open') {
    asksReads += 1;
    return new Response(
      JSON.stringify({ success: true, result: openAsks, pagination: { page: 1, limit: 50, total: openAsks.length } }),
      { status: 200, headers: { 'Content-Type': 'application/json' } },
    );
  }
  return { ok: true } as Response;
}

import { ConfigType } from '@chalie/shared';
import type { ConversationTurnBlock } from '../api/conversation';

/** A minimal but well-formed ConversationTurnBlock for the mocked thread() calls. */
function stubBlock(turnId: number, working: boolean): unknown {
  return {
    turn_id: turnId,
    gist: null,
    preview: `turn ${turnId}`,
    last_activity_at: null,
    working,
    duration_ms: 0,
    messages: [],
  };
}

// A minimal render-function stub standing in for a turn's real render
// component (same pattern as turnDom.spec.ts/sendEcho.spec.ts) — renders its
// identity as data-attributes so a settled turn's content landing in the DOM
// is directly observable, not just inferred from a mock call.
const StubComponent: Component = {
  props: ['block', 'type'],
  render(this: { block: { turn_id: number }; type: string }) {
    return h(
      'div',
      { 'data-turn-id': this.block.turn_id, 'data-type': this.type },
      `stub-${this.block.turn_id}`,
    );
  },
};

/** Fresh module graph per test — session, turnDom and sendEcho all
 *  share the SAME instances within one test (imported in the same epoch,
 *  before the next resetModules() call), but never leak into the next test. */
async function freshSession() {
  vi.resetModules();
  setActivePinia(createPinia());
  const turnDom = await import('../utils/turnDom');
  const { threadPhase } = await import('../utils/threadActivity');
  const { useSessionStore } = await import('./session');
  const sendEcho = await import('../utils/sendEcho');
  return {
    session: useSessionStore(),
    turnDom,
    threadPhase,
    sendEcho,
  };
}

beforeEach(() => {
  sendMock.mockReset();
  threadMock.mockReset();
  stopMock.mockReset();
  queueMock.mockReset();
  stopMock.mockResolvedValue({ cancelled: true, reason: null });
  openAsks = [];
  asksReads = 0;
  vi.stubGlobal('fetch', fakeFetch);
  document.body.innerHTML = '';
});

describe('sendMessage', () => {
  /** A registered spine whose rendered DOM is exactly `html`. */
  async function spineWith(html: string) {
    const ctx = await freshSession();
    const spine = document.body.appendChild(document.createElement('div'));
    ctx.turnDom.registerSurface({
      id: ctx.turnDom.SPINE_SURFACE_ID,
      type: ConfigType.USER,
      container: spine,
      component: {},
    });
    spine.innerHTML = html;
    return { ...ctx, spine };
  }

  const OPENED = {
    queued: false,
    thread_id: 20,
    execution: null,
  };

  it('posts a spine send as a new thread, with no join, and mounts its echo', async () => {
    const { session, spine } = await spineWith('');
    sendMock.mockResolvedValue(OPENED);

    await session.sendMessage('hello there');

    expect(sendMock).toHaveBeenCalledTimes(1);
    expect(sendMock.mock.calls[0]).toEqual(['hello there', expect.any(Function), [], null, ConfigType.USER]);
    expect(spine.querySelector('[data-send-echo]')?.textContent).toContain('hello there');
  });

  it('sends the placeholder text when only files are attached', async () => {
    const { session } = await spineWith('');
    sendMock.mockResolvedValue(OPENED);
    const file = new File(['x'], 'a.png', { type: 'image/png' });

    await session.sendMessage('', [file]);

    expect(sendMock.mock.calls[0]).toEqual(['[File attached]', expect.any(Function), [file], null, ConfigType.USER]);
  });

  it('sends nothing for an empty message', async () => {
    const { session } = await spineWith('');

    await session.sendMessage('');

    expect(sendMock).not.toHaveBeenCalled();
  });

  it('a reply into an idle thread claims the turn for its thread lane at once', async () => {
    const { session, spine } = await spineWith('<div data-turn-id="42" data-type="user"></div>');
    sendMock.mockResolvedValue({ ...OPENED, thread_id: 42 });

    await session.sendMessage('a reply', [], 42, ConfigType.USER);

    expect(sendMock.mock.calls[0]).toEqual(['a reply', expect.any(Function), [], 42, ConfigType.USER]);
    expect(spine.querySelector('[data-turn-id="42"]')?.getAttribute('data-lane-turn-id')).toBe('42');
  });

  it('a reply into a working thread leaves its lane claim as it is', async () => {
    const { session, spine } = await spineWith('<div data-working data-turn-id="42" data-type="user"></div>');
    sendMock.mockResolvedValue({ queued: true, thread_id: 42, execution: null });
    queueMock.mockResolvedValue([]);

    await session.sendMessage('a reply while it works', [], 42, ConfigType.USER);

    expect(spine.querySelector('[data-turn-id="42"]')?.hasAttribute('data-lane-turn-id')).toBe(false);
  });

  it('a send the server kept queued shows as the lane\'s waiting row and drops its echo', async () => {
    const { session, spine } = await spineWith('<div data-working data-turn-id="7" data-type="user"></div>');
    const { usePendingStore } = await import('./pending');
    sendMock.mockResolvedValue({ queued: true, thread_id: 0, execution: null });
    queueMock.mockResolvedValue([
      { thread_id: 0, role: 'user', message: 'second message', attachments: [], time: '2026-01-01T00:00:00Z' },
    ]);

    await session.sendMessage('second message');

    expect(queueMock).toHaveBeenCalledWith(ConfigType.USER);
    expect(usePendingStore().laneFor(ConfigType.USER, 0).map((r) => r.message)).toEqual(['second message']);
    expect(spine.querySelector('[data-send-echo]')).toBeNull();
  });

  it('a send that opened a turn keeps its echo for the turn\'s own content to replace, and reads no queue', async () => {
    const { session, spine } = await spineWith('');
    sendMock.mockResolvedValue(OPENED);

    await session.sendMessage('hello');

    expect(queueMock).not.toHaveBeenCalled();
    expect(spine.querySelector('[data-send-echo]')).not.toBeNull();
  });

  it('a failed POST clears the echo and shows the error', async () => {
    const { session, spine } = await spineWith('');
    sendMock.mockImplementationOnce(async (_text: string, onSendFailure: (m: string) => void) => {
      onSendFailure('Chat request failed.');
      return null;
    });

    await session.sendMessage('hello');

    expect(spine.querySelector('[data-send-echo]')).toBeNull();
    expect(session.errorMessage).toBe('Chat request failed.');
  });
});

describe('requestStop — undo event', () => {
  it('dispatches session:turn-interrupted with {text: restoreText, turnId: dockScope}, turning the FILE_PLACEHOLDER back into empty text', async () => {
    const { session } = await freshSession();
    const received: Array<{ text: string; turnId: number | null }> = [];
    document.addEventListener('session:turn-interrupted', (e) => {
      received.push((e as CustomEvent<{ text: string; turnId: number | null }>).detail);
    });

    await session.requestStop(null, ConfigType.USER, 100, 'draft text');
    expect(received[0]).toEqual({ text: 'draft text', turnId: 100 });

    // '[File attached]' is the file-only placeholder the InputDock echoes as
    // restoreText when the interrupted turn carried no typed text — it must
    // never be handed back to the user as literal draft content.
    await session.requestStop(null, ConfigType.USER, null, '[File attached]');
    expect(received[1]).toEqual({ text: '', turnId: null });
  });
});

describe('requestStop — only a message the cancel removes goes back to the dock', () => {
  // The real TurnView renders every copy, so the rows a cancel would drop carry
  // the same `data-dropped-on-cancel` marker the app paints: the working turn's
  // trailing user rows nothing has answered, stopping at one that joined it.
  async function spineRendering(block: ConversationTurnBlock) {
    const ctx = await freshSession();
    const { default: TurnView } = await import('../components/conversation/TurnView.vue');
    const spine = document.body.appendChild(document.createElement('div'));
    ctx.turnDom.registerSurface({
      id: ctx.turnDom.SPINE_SURFACE_ID, type: ConfigType.USER, container: spine, component: TurnView,
    });
    ctx.turnDom.upsertTurnToSurfaces(block, ConfigType.USER);
    return { ...ctx, spine, TurnView };
  }

  function row(
    id: number,
    role: 'user' | 'assistant',
    content: string,
    extra: Partial<ConversationTurnBlock['messages'][number]> = {},
  ): ConversationTurnBlock['messages'][number] {
    return {
      id: String(id), role, content, timestamp: '2026-01-01 00:00:00', day: '2026-01-01', created_at: '2026-01-01T00:00:00Z', turn_id: 12, ...extra,
    };
  }

  function turn12(messages: ConversationTurnBlock['messages'], working: boolean): ConversationTurnBlock {
    return {
      turn_id: 12, gist: null, preview: 'turn 12', last_activity_at: null, working, duration_ms: 0,
      type: ConfigType.USER, messages,
    };
  }

  /** Collects every `session:turn-interrupted` the stop dispatches. */
  function listenForRestores(): { received: Array<{ text: string; turnId: number | null }>; stop: () => void } {
    const received: Array<{ text: string; turnId: number | null }> = [];
    const onInterrupted = (e: Event): void => {
      received.push((e as CustomEvent<{ text: string; turnId: number | null }>).detail);
    };
    document.addEventListener('session:turn-interrupted', onInterrupted);
    return { received, stop: () => document.removeEventListener('session:turn-interrupted', onInterrupted) };
  }

  it('a message joined into the turn stays in the transcript after Stop, so it is NOT handed back to the dock', async () => {
    const rows = [row(1, 'user', 'plan my trip to Rome'), row(2, 'user', 'make it three days', { joined: true })];
    const { session, turnDom, spine } = await spineRendering(turn12(rows, true));
    // What the dock hands over: the last user row, read off the DOM before the stop.
    const restoreText = turnDom.lastUserText(spine);
    expect(restoreText).toBe('make it three days');
    // The cancel strands the joined row unread but keeps it, and the opener before it.
    threadMock.mockResolvedValue(turn12(rows, false));
    const { received, stop } = listenForRestores();

    await session.requestStop(12, ConfigType.USER, null, restoreText);
    stop();

    expect(received).toEqual([]);
    expect(Array.from(spine.querySelectorAll('[data-user-text]')).map((r) => (r as HTMLElement).dataset.userText))
      .toEqual(['plan my trip to Rome', 'make it three days']);
  });

  it('a message the turn already answered stays too: a stop after an interim reply hands nothing back', async () => {
    const rows = [row(1, 'user', 'plan my trip to Rome'), row(2, 'assistant', 'looking at flights first')];
    const { session, turnDom, spine } = await spineRendering(turn12(rows, true));
    threadMock.mockResolvedValue(turn12(rows, false));
    const { received, stop } = listenForRestores();

    await session.requestStop(12, ConfigType.USER, null, turnDom.lastUserText(spine));
    stop();

    expect(received).toEqual([]);
  });

  it('a cancelled opener the backend strips (nothing after it) IS handed back — once the server accepts the stop, never while it could still refuse it', async () => {
    const { session, turnDom, spine } = await spineRendering(turn12([row(1, 'user', 'plan my trip to Rome')], true));
    const restoreText = turnDom.lastUserText(spine);
    // Nothing answered or joined after the opener: the cancel strips it, and a
    // turn with no rows left is removed from every surface.
    threadMock.mockResolvedValue(turn12([], false));
    let accept: (ack: unknown) => void = () => { /* replaced below */ };
    stopMock.mockImplementationOnce(() => new Promise((resolve) => { accept = resolve; }));
    const { received, stop } = listenForRestores();

    const stopping = session.requestStop(12, ConfigType.USER, null, restoreText);
    await Promise.resolve();
    expect(received).toEqual([]);
    accept({ cancelled: true, reason: null });
    await stopping;
    stop();

    expect(received).toEqual([{ text: 'plan my trip to Rome', turnId: null }]);
    expect(turnDom.getTurnEl(12, ConfigType.USER, spine)).toBeNull();
  });

  it('what the cancel strips is judged from the copy as it stood before the stop: the cancelled frame that redraws the copy without it lands before the server answers', async () => {
    const opener = [row(1, 'user', 'plan my trip to Rome'), row(2, 'assistant', 'Rome it is', { settled: true })];
    const { session, turnDom, TurnView } = await spineRendering(turn12(opener, false));
    const panel = document.body.appendChild(document.createElement('div'));
    turnDom.registerSurface({
      id: 'panel', type: ConfigType.USER, container: panel, component: TurnView,
      props: { fullThread: true }, accepts: (id) => id === 12,
    });
    turnDom.upsertTurnToSurfaces(
      turn12([...opener, row(3, 'user', 'what about Florence?', { thread_message: true })], true), ConfigType.USER,
    );
    const restoreText = turnDom.lastUserText(panel);
    // The cancel strips the unanswered reply but keeps the opener, so the
    // turn's copy survives the redraw — just without the reply.
    threadMock.mockResolvedValue(turn12(opener, false));
    const { reconcileCancelledTurn } = await import('../utils/cancelReconcile');
    stopMock.mockImplementationOnce(async () => {
      await reconcileCancelledTurn(12, ConfigType.USER);
      expect(panel.querySelector('[data-user-text="what about Florence?"]')).toBeNull();
      return { cancelled: true, reason: null };
    });
    const { received, stop } = listenForRestores();

    await session.requestStop(12, ConfigType.USER, 12, restoreText);
    stop();

    expect(received).toEqual([{ text: 'what about Florence?', turnId: 12 }]);
  });

  it('a stop whose answer is lost after its cancelled frame already redrew the copy still hands the stripped reply back, with no failure banner', async () => {
    const opener = [row(1, 'user', 'plan my trip to Rome'), row(2, 'assistant', 'Rome it is', { settled: true })];
    const { session, turnDom, TurnView } = await spineRendering(turn12(opener, false));
    const panel = document.body.appendChild(document.createElement('div'));
    turnDom.registerSurface({
      id: 'panel', type: ConfigType.USER, container: panel, component: TurnView,
      props: { fullThread: true }, accepts: (id) => id === 12,
    });
    turnDom.upsertTurnToSurfaces(
      turn12([...opener, row(3, 'user', 'what about Florence?', { thread_message: true })], true), ConfigType.USER,
    );
    const restoreText = turnDom.lastUserText(panel);
    threadMock.mockResolvedValue(turn12(opener, false));
    vi.spyOn(console, 'error').mockImplementation(() => { /* the lost answer is still logged */ });
    const { reconcileCancelledTurn } = await import('../utils/cancelReconcile');
    // The server commits the cancel and its frame redraws the copy — then the
    // answer to the stop is lost on the way back.
    stopMock.mockImplementationOnce(async () => {
      await reconcileCancelledTurn(12, ConfigType.USER);
      expect(panel.querySelector('[data-user-text="what about Florence?"]')).toBeNull();
      throw new Error('HTTP 504');
    });
    const { received, stop } = listenForRestores();

    await session.requestStop(12, ConfigType.USER, 12, restoreText);
    stop();

    expect(session.errorMessage).toBeNull();
    expect(received).toEqual([{ text: 'what about Florence?', turnId: 12 }]);
  });

  it('a failed refetch after the cancel still leaves the opener handed back to the dock', async () => {
    const { session, turnDom, spine } = await spineRendering(turn12([row(1, 'user', 'plan my trip to Rome')], true));
    threadMock.mockRejectedValue(new Error('network down'));
    const { received, stop } = listenForRestores();

    await session.requestStop(12, ConfigType.USER, null, turnDom.lastUserText(spine));
    stop();

    expect(received).toEqual([{ text: 'plan my trip to Rome', turnId: null }]);
  });

  it('a thread reply\'s joined follow-up is kept by judging the thread panel\'s own copy, since the spine\'s copy hides thread rows', async () => {
    const opener = [row(1, 'user', 'plan my trip to Rome'), row(2, 'assistant', 'Rome it is', { settled: true })];
    const { session, turnDom, spine, TurnView } = await spineRendering(turn12(opener, false));
    const panel = document.body.appendChild(document.createElement('div'));
    turnDom.registerSurface({
      id: 'panel', type: ConfigType.USER, container: panel, component: TurnView,
      props: { fullThread: true }, accepts: (id) => id === 12,
    });
    const rows = [
      ...opener,
      row(3, 'user', 'what about Florence?', { thread_message: true }),
      row(4, 'user', 'and Venice?', { thread_message: true, joined: true }),
    ];
    turnDom.upsertTurnToSurfaces(turn12(rows, true), ConfigType.USER);
    // Only the panel shows the thread rows.
    const restoreText = turnDom.lastUserText(panel);
    expect(restoreText).toBe('and Venice?');
    expect(spine.querySelectorAll('[data-user-text]')).toHaveLength(1);
    // The reply's cancel keeps the joined 'and Venice?' row and what precedes it.
    threadMock.mockResolvedValue(turn12(rows, false));
    const { received, stop } = listenForRestores();

    await session.requestStop(12, ConfigType.USER, 12, restoreText);
    stop();

    expect(received).toEqual([]);
  });

  it('a thread reply the turn has not answered is handed back from the panel\'s copy', async () => {
    const opener = [row(1, 'user', 'plan my trip to Rome'), row(2, 'assistant', 'Rome it is', { settled: true })];
    const { session, turnDom, TurnView } = await spineRendering(turn12(opener, false));
    const panel = document.body.appendChild(document.createElement('div'));
    turnDom.registerSurface({
      id: 'panel', type: ConfigType.USER, container: panel, component: TurnView,
      props: { fullThread: true }, accepts: (id) => id === 12,
    });
    const rows = [...opener, row(3, 'user', 'what about Florence?', { thread_message: true })];
    turnDom.upsertTurnToSurfaces(turn12(rows, true), ConfigType.USER);
    threadMock.mockResolvedValue(turn12(opener, false));
    const { received, stop } = listenForRestores();

    await session.requestStop(12, ConfigType.USER, 12, turnDom.lastUserText(panel));
    stop();

    expect(received).toEqual([{ text: 'what about Florence?', turnId: 12 }]);
  });
});

describe('requestStop — DELETE only fires for a confirmed in-flight turn', () => {
  it('skips the DELETE for a turnId with no rendered element and no live signal, but fires it once the turn is confirmed working', async () => {
    const { session, turnDom } = await freshSession();
    threadMock.mockResolvedValue(stubBlock(11, false));

    // Turn 10 was never confirmed working (stale/late click on an
    // already-settled turn) — must not hit the network.
    await session.requestStop(10, ConfigType.USER, null, '');
    expect(stopMock).not.toHaveBeenCalled();

    // Turn 11 is confirmed working via a live setTurnWorking signal alone
    // (no rendered element) — the DELETE must fire.
    turnDom.setTurnWorking(11, ConfigType.USER, true);
    await session.requestStop(11, ConfigType.USER, null, '');
    expect(stopMock).toHaveBeenCalledWith(11, ConfigType.USER);
  });

  it('undoes nothing while the DELETE is in flight, then clears working and refetches (stale pre-cancel content must never be fetched ahead of the cancel)', async () => {
    const { session, turnDom } = await freshSession();
    threadMock.mockResolvedValue(stubBlock(12, false));
    const handBacks: unknown[] = [];
    document.addEventListener('session:turn-interrupted', (e) => { handBacks.push((e as CustomEvent).detail); });

    let resolveDelete: (v: unknown) => void = () => { /* replaced below */ };
    stopMock.mockImplementationOnce(() => new Promise((resolve) => { resolveDelete = resolve; }));

    turnDom.setTurnWorking(12, ConfigType.USER, true);
    const stopping = session.requestStop(12, ConfigType.USER, 12, 'draft');

    // Until the server accepts the stop the turn may still be running, so its
    // spinner (and stop control), its draft and its content all stay put.
    await Promise.resolve();
    expect(turnDom.isTurnWorking(12, ConfigType.USER)).toBe(true);
    expect(handBacks).toEqual([]);
    expect(threadMock).not.toHaveBeenCalled();

    resolveDelete({ cancelled: true, reason: null });
    await stopping;
    expect(turnDom.isTurnWorking(12, ConfigType.USER)).toBe(false);
    expect(handBacks).toEqual([{ text: 'draft', turnId: 12 }]);
    expect(threadMock).toHaveBeenCalledWith(12, ConfigType.USER);
  });
});

describe('requestStop — a stop that fails', () => {
  it('says so in the dock banner and undoes nothing, leaving the turn running and stoppable; a retry then stops it and takes the banner down', async () => {
    const { session, turnDom } = await freshSession();
    // The re-read after the refused DELETE finds the turn still running; the
    // retry's reconcile then reads it stopped.
    threadMock.mockResolvedValueOnce(stubBlock(14, true)).mockResolvedValue(stubBlock(14, false));
    const logged = vi.spyOn(console, 'error').mockImplementation(() => { /* asserted below */ });
    const handBacks: unknown[] = [];
    document.addEventListener('session:turn-interrupted', (e) => { handBacks.push((e as CustomEvent).detail); });
    stopMock.mockRejectedValueOnce(new Error('HTTP 500'));

    turnDom.setTurnWorking(14, ConfigType.USER, true);
    await session.requestStop(14, ConfigType.USER, 14, 'draft');

    expect(session.errorMessage).toBe("Couldn't stop and undo. Try again.");
    expect(logged).toHaveBeenCalled();
    expect(turnDom.isTurnWorking(14, ConfigType.USER)).toBe(true);
    expect(handBacks).toEqual([]);
    // The one read is the re-read that found it still running: nothing reconciled.
    expect(threadMock).toHaveBeenCalledTimes(1);

    await session.requestStop(14, ConfigType.USER, 14, 'draft');

    expect(stopMock).toHaveBeenCalledTimes(2);
    expect(session.errorMessage).toBeNull();
    expect(turnDom.isTurnWorking(14, ConfigType.USER)).toBe(false);
    expect(handBacks).toEqual([{ text: 'draft', turnId: 14 }]);
  });

  it('stays quiet when the turn had already ended (no_active_turn), and leaves an unrelated error on the banner alone', async () => {
    const { session, turnDom } = await freshSession();
    threadMock.mockResolvedValue(stubBlock(15, false));
    stopMock.mockResolvedValueOnce({ cancelled: null, reason: 'no_active_turn' });
    session.errorMessage = 'Provider quota exceeded';

    turnDom.setTurnWorking(15, ConfigType.USER, true);
    await session.requestStop(15, ConfigType.USER, null, '');

    expect(session.errorMessage).toBe('Provider quota exceeded');
    expect(turnDom.isTurnWorking(15, ConfigType.USER)).toBe(false);
    expect(threadMock).toHaveBeenCalledWith(15, ConfigType.USER);
  });

  /** A spine to render into, with the dock's send echo standing in for the
   *  message the turn is working on. */
  async function spineWithEcho(text: string) {
    const ctx = await freshSession();
    const spine = document.body.appendChild(document.createElement('div'));
    ctx.turnDom.registerSurface({
      id: ctx.turnDom.SPINE_SURFACE_ID, type: ConfigType.USER, container: spine, component: StubComponent,
    });
    ctx.sendEcho.mountSendEcho(text, null, ConfigType.USER);
    expect(spine.querySelector('[data-send-echo]')).not.toBeNull();
    return { ...ctx, spine };
  }

  it('takes a stop whose answer was lost as accepted when the turn is found stopped: the banner an earlier refusal left comes down, the message goes back to the dock and its echo is gone', async () => {
    const { session, turnDom, spine } = await spineWithEcho('draft');
    vi.spyOn(console, 'error').mockImplementation(() => { /* the lost answer is still logged */ });
    const handBacks: unknown[] = [];
    document.addEventListener('session:turn-interrupted', (e) => { handBacks.push((e as CustomEvent).detail); });
    // The first stop is refused and the turn keeps running; the retry stops
    // it, but its answer never arrives.
    stopMock.mockRejectedValueOnce(new Error('HTTP 500')).mockRejectedValueOnce(new Error('HTTP 502'));
    threadMock
      .mockResolvedValueOnce(stubBlock(16, true))
      .mockResolvedValue({ ...(stubBlock(16, false) as object), cancelled: true, type: ConfigType.USER });

    turnDom.setTurnWorking(16, ConfigType.USER, true);
    await session.requestStop(16, ConfigType.USER, null, 'draft');
    expect(session.errorMessage).toBe("Couldn't stop and undo. Try again.");
    expect(handBacks).toEqual([]);

    await session.requestStop(16, ConfigType.USER, null, 'draft');

    expect(session.errorMessage).toBeNull();
    expect(handBacks).toEqual([{ text: 'draft', turnId: null }]);
    expect(spine.querySelector('[data-send-echo]')).toBeNull();
    expect(turnDom.isTurnWorking(16, ConfigType.USER)).toBe(false);
  });

  it('still says the stop failed when the answer was lost and the turn cannot be re-read: the message and its echo stay put', async () => {
    const { session, turnDom, spine } = await spineWithEcho('draft');
    vi.spyOn(console, 'error').mockImplementation(() => { /* both failures are logged */ });
    const handBacks: unknown[] = [];
    document.addEventListener('session:turn-interrupted', (e) => { handBacks.push((e as CustomEvent).detail); });
    stopMock.mockRejectedValueOnce(new TypeError('Failed to fetch'));
    threadMock.mockRejectedValue(new TypeError('Failed to fetch'));

    turnDom.setTurnWorking(17, ConfigType.USER, true);
    await session.requestStop(17, ConfigType.USER, null, 'draft');

    expect(session.errorMessage).toBe("Couldn't stop and undo. Try again.");
    expect(handBacks).toEqual([]);
    expect(spine.querySelector('[data-send-echo]')).not.toBeNull();
    expect(turnDom.isTurnWorking(17, ConfigType.USER)).toBe(true);
  });
});

describe('reconnect reconcile', () => {
  it('onConnect re-reads the open asks, so an ask still open across a reload or a dropped socket waits again — once, and only while the server still has it', async () => {
    const { session } = await freshSession();
    const { useAsksStore } = await import('@chalie/shared');
    const asks = useAsksStore();
    const readInbox = {
      ask_id: 'ask-1',
      kind: 'permission',
      asked_at: '2026-10-07T06:32:11+00:00',
      data: { action_id: 'email.read', summary: 'Read the inbox', origin: { type: ConfigType.USER, turn_id: 7, forked: true } },
    };
    openAsks = [readInbox];

    session.init();
    expect(asks.queue).toEqual([]);
    wsCallbacks.onConnect();
    await flushPromises();

    expect(asksReads).toBe(1);
    expect(asks.queue).toEqual([readInbox]);

    // A second connect (reconnect) re-reads and dedupes — the same ask is not queued twice.
    wsCallbacks.onConnect();
    await flushPromises();
    expect(asksReads).toBe(2);
    expect(asks.queue.map((a) => a.ask_id)).toEqual(['ask-1']);

    // An ask answered elsewhere while the socket was down: its close frame was
    // missed, so the next connect's read drops it.
    openAsks = [];
    wsCallbacks.onConnect();
    await flushPromises();
    expect(asksReads).toBe(3);
    expect(asks.queue).toEqual([]);
  });

  it('onConnect re-reads every type\'s waiting rows, so a schedule\'s fire waiting in its thread shows on a device that only just connected', async () => {
    const { session } = await freshSession();
    const { usePendingStore } = await import('./pending');
    const fire = { thread_id: 12, role: 'schedule', message: 'Daily brief', attachments: [], time: '2026-11-28T08:00:00Z' };
    queueMock.mockImplementation(async (type: string) => (type === ConfigType.SCHEDULED ? [fire] : []));

    session.init();
    wsCallbacks.onConnect();
    await flushPromises();

    expect(queueMock.mock.calls.map((call) => call[0]).sort()).toEqual(Object.values(ConfigType).sort());
    expect(usePendingStore().laneFor(ConfigType.SCHEDULED, 12)).toEqual([fire]);
    expect(usePendingStore().laneFor(ConfigType.USER, 0)).toEqual([]);
  });

  it('onDisconnect snapshots every in-flight turn (rendered AND live-only) into _offlineWorking, then clears all visual working state', async () => {
    const { session, turnDom } = await freshSession();
    session.init();

    const container = document.body.appendChild(document.createElement('div'));
    container.innerHTML = '<div data-working data-turn-id="5" data-type="user"></div>';
    turnDom.setTurnWorking(6, ConfigType.USER, true); // live signal only, never rendered

    wsCallbacks.onDisconnect();

    expect(session._offlineWorking).toEqual(new Set(['user:5', 'user:6']));
    expect(container.querySelector('[data-turn-id="5"]')?.hasAttribute('data-working')).toBe(false);
    expect(turnDom.isTurnWorking(5, ConfigType.USER)).toBe(false);
    expect(turnDom.isTurnWorking(6, ConfigType.USER)).toBe(false);
  });

  it('onDisconnect drops every delegate call\'s live pills, whose settling frame died with the socket, and leaves a user turn\'s pills for the reconcile', async () => {
    const { session } = await freshSession();
    const { liveTrailsFor, startLiveTool } = await import('../utils/liveActTrail');
    session.init();
    startLiveTool('delegate:web_search', 12, 31, 'fetch_url', 'museum.example/hours');
    startLiveTool('delegate:code_agent', 4, 32, 'read_file');
    startLiveTool(ConfigType.USER, 12, 33, 'web_search', 'museum hours');

    wsCallbacks.onDisconnect();

    expect(liveTrailsFor('delegate:web_search', 12)).toEqual([]);
    expect(liveTrailsFor('delegate:code_agent', 4)).toEqual([]);
    // Same turn id on the user channel: a different turn, not swept up.
    expect(liveTrailsFor(ConfigType.USER, 12)[0]?.pills.map((p) => p.id)).toEqual(['33']);
  });

  it('onDisconnect lets go of speech still being prepared, whose ready frame may have died with the socket, and keeps what is settled', async () => {
    const { session } = await freshSession();
    const { useVoiceTranscriptsStore } = await import('./voiceTranscripts');
    const voice = useVoiceTranscriptsStore();
    session.init();
    voice.record(58, 'pending');
    voice.record(59, 'ready');
    voice.record(60, 'failed');

    wsCallbacks.onDisconnect();

    expect(voice.stateFor(58)).toBeNull();
    expect(voice.stateFor(59)).toBe('ready');
    expect(voice.stateFor(60)).toBe('failed');
  });

  it('_reconcileWorking settles a snapshotted turn whose refetch says it is no longer working and restores the spinner for one still working', async () => {
    const { session, turnDom, threadPhase } = await freshSession();
    session._offlineWorking.add('user:5'); // will refetch as settled
    session._offlineWorking.add('user:6'); // will refetch as still working
    threadMock.mockImplementation(async (turnId: number) => {
      if (turnId === 5) return stubBlock(5, false);
      if (turnId === 6) return stubBlock(6, true);
      throw new Error(`unexpected turnId ${turnId}`);
    });

    await session._reconcileWorking();

    expect(session._offlineWorking.size).toBe(0);
    expect(turnDom.isTurnWorking(5, ConfigType.USER)).toBe(false); // settled, no longer working
    // D16: _reconcileWorking stamps setTurnDone(5, ..., true) for any settled
    // turn the panel doesn't have open (see session.ts _reconcileWorking) —
    // turnDom's `_liveDone` record makes that observable via threadPhase even
    // though nothing re-rendered turn 5's element in this test.
    expect(threadPhase(5, ConfigType.USER)).toBe('done');
    expect(turnDom.isTurnWorking(6, ConfigType.USER)).toBe(true); // restored
    expect(threadPhase(6, ConfigType.USER)).toBe('working');
  });

  it('keeps a key snapshotted when its refetch fails, so the next reconnect retries it', async () => {
    const { session } = await freshSession();
    session._offlineWorking.add('user:9');
    threadMock.mockRejectedValueOnce(new Error('network down'));

    await session._reconcileWorking();

    expect(session._offlineWorking.has('user:9')).toBe(true);
  });

  it('the settled branch renders the turn\'s real content into the spine surface AND clears a send echo stranded by the outage', async () => {
    const { session, turnDom, sendEcho } = await freshSession();
    const spineContainer = document.body.appendChild(document.createElement('div'));
    turnDom.registerSurface({
      id: turnDom.SPINE_SURFACE_ID,
      type: ConfigType.USER,
      container: spineContainer,
      component: StubComponent,
    });

    // A send echo was standing in for turn 21's content when the WS dropped
    // mid-turn — the outage swallowed its updated/completed frames (no
    // replay), so nothing else will EVER upsert this turn or clear the echo
    // except this reconcile.
    sendEcho.mountSendEcho('typed right before the drop', null, ConfigType.USER);
    expect(spineContainer.querySelector('[data-send-echo]')).not.toBeNull();

    session._offlineWorking.add(`${ConfigType.USER}:21`);
    threadMock.mockResolvedValue({
      turn_id: 21, gist: null, preview: 'reply', last_activity_at: null,
      working: false, duration_ms: 0, type: ConfigType.USER,
      messages: [{ id: '210', role: 'assistant', content: 'the real reply', timestamp: '2026-01-01 00:00:00', turn_id: 21 }],
    });

    await session._reconcileWorking();

    // The real content actually rendered — without this, a turn whose
    // frames were lost during the outage would never appear on reconnect.
    expect(turnDom.getTurnEl(21, ConfigType.USER, spineContainer)).not.toBeNull();
    // And the stranded echo is gone — the land hook fired as part of that
    // same upsert, exactly as it would for a live 'updated' frame.
    expect(spineContainer.querySelector('[data-send-echo]')).toBeNull();

    spineContainer.remove();
  });
});

describe('the slide-over panel target — a thread (turn id + type) or a delegate transcript (channel + turn id)', () => {
  const SEARCH = { channel: 'delegate:web_search', turn_id: 12 };
  const AGENT = { channel: 'delegate:code_agent', turn_id: 3 };

  it('opening a delegate transcript replaces an open thread: the delegate is the target and no thread id is left behind', async () => {
    const { session } = await freshSession();
    session.openThreadPanel(5, ConfigType.USER);
    expect(session.panelThreadId).toBe(5);
    expect(session.panelType).toBe(ConfigType.USER);
    expect(session.panelDelegate).toBeNull();

    session.openDelegatePanel(SEARCH);

    expect(session.panelDelegate).toEqual(SEARCH);
    expect(session.panelThreadId).toBeNull();
  });

  it('opening a thread replaces an open delegate transcript and takes the thread\'s own type', async () => {
    const { session } = await freshSession();
    session.openDelegatePanel(SEARCH);

    session.openThreadPanel(9, ConfigType.SCHEDULED);

    expect(session.panelDelegate).toBeNull();
    expect(session.panelThreadId).toBe(9);
    expect(session.panelType).toBe(ConfigType.SCHEDULED);
  });

  it('a second delegate click replaces the first, even for the same turn id on another channel', async () => {
    const { session } = await freshSession();
    session.openDelegatePanel(SEARCH);
    session.openDelegatePanel(AGENT);
    expect(session.panelDelegate).toEqual(AGENT);

    session.openDelegatePanel({ channel: 'delegate:code_agent', turn_id: SEARCH.turn_id });
    expect(session.panelDelegate).toEqual({ channel: 'delegate:code_agent', turn_id: 12 });
    expect(session.panelThreadId).toBeNull();
  });

  it('closing clears whichever target was open, thread or delegate', async () => {
    const { session } = await freshSession();

    session.openThreadPanel(5, ConfigType.USER);
    session.closeThreadPanel();
    expect(session.panelThreadId).toBeNull();
    expect(session.panelDelegate).toBeNull();

    session.openDelegatePanel(SEARCH);
    session.closeThreadPanel();
    expect(session.panelThreadId).toBeNull();
    expect(session.panelDelegate).toBeNull();
  });

  it('opening a thread clears its standing "done" marker, but opening a delegate transcript with the same turn id leaves the user turn\'s marker alone', async () => {
    const { session, turnDom } = await freshSession();
    turnDom.setTurnDone(12, ConfigType.USER, true);
    expect(turnDom.isTurnDone(12, ConfigType.USER)).toBe(true);

    // A delegate's turn 12 is not the user's turn 12.
    session.openDelegatePanel(SEARCH);
    expect(turnDom.isTurnDone(12, ConfigType.USER)).toBe(true);

    session.openThreadPanel(12, ConfigType.USER);
    expect(turnDom.isTurnDone(12, ConfigType.USER)).toBe(false);
  });
});
