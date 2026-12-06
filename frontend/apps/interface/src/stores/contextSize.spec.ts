// @vitest-environment happy-dom
/**
 * Context-size store — feature specs for the ring's single live feed.
 *
 * Drives the REAL router (`utils/driftDispatcher.ts::dispatchDrift`) with the
 * exact `context_size` wire shape `models/turn_signal.py` emits, into the REAL
 * Pinia store, and reads back through the REAL getter an InputDock renders with.
 * Zero mocks of in-process code — the only stub is `@chalie/shared`'s network
 * boundary, which this path never calls.
 *
 * The contract under test is the one the frame has to satisfy: one number per
 * thread — the share (0..1) of its context window its last kept response filled
 * — keyed by the FULL `(type, turn_id)` pair, since a turn id is only unique PER
 * TYPE. Nothing carries tokens or a window any more, so the interface rescales
 * nothing; and a dock with no thread (the thread list's, where a message opens a
 * NEW thread) reads nothing at all.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';

// The network boundary — imported by the dispatcher's module graph, never
// reached by a context_size frame (it triggers no refetch).
vi.mock('@chalie/shared', () => ({
  api: { get: vi.fn(), post: vi.fn() },
  getWebSocket: () => ({}),
  ConfigType: { USER: 'user', SCHEDULED: 'scheduled' },
  AuthError: class extends Error {},
}));

import { dispatchDrift, registerSessionHooks } from '../utils/driftDispatcher';
import { useContextSizeStore } from './contextSize';

/** The frame the MessageProcessor pushes once per kept response (turn_signal.py):
 *  that thread's stored reading, already measured against its window. */
function contextSizeFrame(type: string, turnId: number, contextSize: number) {
  return { status: 'context_size', type, turn_id: turnId, context_size: contextSize };
}

describe('context_size frame → ring', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    // The dispatcher demands hooks; a context_size frame uses none of them.
    registerSessionHooks({
      getPanelThreadId: () => null,
      getPanelType: () => 'user',
      setErrorMessage: () => { /* unused */ },
      finishTurn: async () => { /* unused */ },
    });
  });

  it('paints the thread the frame names, and keeps two threads independent', () => {
    const store = useContextSizeStore();

    dispatchDrift(contextSizeFrame('user', 10, 0.01) as never);
    dispatchDrift(contextSizeFrame('user', 20, 0.7) as never);

    expect(store.sizeFor('user', 10)).toBe(0.01);
    expect(store.sizeFor('user', 20)).toBe(0.7);
  });

  it('keeps the latest reading when a thread answers again', () => {
    const store = useContextSizeStore();

    dispatchDrift(contextSizeFrame('user', 10, 0.4) as never);
    dispatchDrift(contextSizeFrame('user', 10, 0.6) as never);

    expect(store.sizeFor('user', 10)).toBe(0.6);
  });

  it('keys by type as well as turn id — a scheduled turn never paints the user thread numbered the same', () => {
    const store = useContextSizeStore();

    dispatchDrift(contextSizeFrame('user', 8, 0.3) as never);
    dispatchDrift(contextSizeFrame('scheduled', 8, 0.9) as never);

    expect(store.sizeFor('user', 8)).toBe(0.3);
    expect(store.sizeFor('scheduled', 8)).toBe(0.9);
  });

  it('gives the thread-list dock nothing: it has no thread to read, and no fallback to the channel latest', () => {
    const store = useContextSizeStore();
    dispatchDrift(contextSizeFrame('user', 42, 0.25) as never);

    // InputDock.vue's `props.turnId` default for the footer/spine dock.
    expect(store.sizeFor('user', null)).toBeNull();
  });

  it('renders no meter for a thread that has spent nothing, rather than a fabricated zero', () => {
    const store = useContextSizeStore();

    expect(store.sizeFor('user', null)).toBeNull();
    expect(store.sizeFor('user', 99)).toBeNull();
  });

  it('drops a frame missing its reading instead of painting a zeroed meter', () => {
    const store = useContextSizeStore();
    dispatchDrift(contextSizeFrame('user', 42, 0.25) as never);

    // The backend stays silent when a response reported no token count; a
    // malformed frame must not erase the thread's last real reading.
    dispatchDrift({ status: 'context_size', type: 'user', turn_id: 42 } as never);

    expect(store.sizeFor('user', 42)).toBe(0.25);
  });

  it("leaves no entry for a delegate turn's frame — the ring reads the conversation's own threads", () => {
    const store = useContextSizeStore();

    dispatchDrift({
      status: 'context_size',
      channel: 'delegate:web_search:12',
      turn_id: 5,
      context_size: 0.4,
    } as never);

    expect(store.sizeFor('user', 5)).toBeNull();
    expect(store.byKey).toEqual({});
  });

  it('clears a thread with no reading, the way a fetched payload carrying null arrives', () => {
    const store = useContextSizeStore();
    store.set('user', 7, 0.5);

    store.set('user', 7, null);

    expect(store.sizeFor('user', 7)).toBeNull();
    expect(store.byKey).toEqual({});
  });
});
