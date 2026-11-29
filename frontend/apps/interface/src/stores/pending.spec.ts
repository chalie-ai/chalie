// @vitest-environment happy-dom
/**
 * Pending-message store — the backend's server-side queue, one lane at a time.
 *
 * Drives the REAL router (`utils/driftDispatcher.ts::dispatchDrift`) with the
 * exact `message_queue` wire shape the backend emits, through the REAL
 * `api/conversation.ts` read, into the REAL Pinia store, and reads back
 * through the REAL lane getter. The only stub is `@chalie/shared`'s network
 * boundary — which this path DOES reach, since the frame triggers a queue
 * read.
 *
 * The contract under test: the frame is addressed by `type` ALONE (it carries
 * no turn_id — a delegate's arrives with `type` null and its delegate
 * `channel` in its place, and refreshes nothing); a response from an older
 * read never overwrites a newer one, even when it lands later.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';

const { queueGetMock } = vi.hoisted(() => ({ queueGetMock: vi.fn() }));
vi.mock('@chalie/shared', () => ({
  api: { get: queueGetMock, post: vi.fn() },
  getWebSocket: () => ({}),
  ConfigType: { USER: 'user', SCHEDULED: 'scheduled', DISCOVERY: 'discovery' },
  AuthError: class extends Error {},
}));

import { dispatchDrift, registerSessionHooks } from '../utils/driftDispatcher';
import { usePendingStore } from './pending';
import type { ConversationQueuedMessage } from '../api/conversation';

/** One queue row; `over` fills the lane/role/message a test cares about. */
function queued(over: Partial<ConversationQueuedMessage> = {}): ConversationQueuedMessage {
  return {
    thread_id: 0,
    role: 'user',
    message: 'hi',
    attachments: [],
    time: '2026-01-01T00:00:00Z',
    ...over,
  };
}

/** The frame the backend pushes whenever a lane's waiting messages change. */
function messageQueueFrame(type: string | null, threadId: number, channel?: string) {
  const data: Record<string, unknown> = { status: 'message_queue', type, thread_id: threadId };
  if (channel != null) data.channel = channel;
  return data as never;
}

describe('message_queue frame → pending store', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    setActivePinia(createPinia());
    // The dispatcher demands hooks; a message_queue frame uses none of them.
    registerSessionHooks({
      getPanelThreadId: () => null,
      getPanelType: () => 'user',
      setErrorMessage: () => { /* unused */ },
      finishTurn: async () => { /* unused */ },
    });
    queueGetMock.mockResolvedValue({ success: true, result: { messages: [] } });
  });

  it('re-reads the queue for the frame\'s type — the frame has no turn_id, so the type comes straight off it', async () => {
    const store = usePendingStore();
    const rows = [
      queued({ message: 'first' }),
      queued({ message: 'second' }),
      queued({ role: 'delegate:alice:1', message: 'an agent waited too' }),
      queued({ thread_id: 7, message: 'a reply into thread 7' }),
    ];
    queueGetMock.mockResolvedValue({ success: true, result: { messages: rows } });

    dispatchDrift(messageQueueFrame('user', 0));
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(queueGetMock).toHaveBeenCalledTimes(1);
    expect(queueGetMock).toHaveBeenCalledWith('/api/threads/queue?type=user');
    expect(store.byType['user']).toEqual(rows);
    // The lane getter hands back THAT lane's rows only — oldest first, the
    // person's and the agent's alike, the other thread's row out.
    expect(store.laneFor('user', 0)).toEqual(rows.slice(0, 3));
  });

  it('a delegate-channel frame refreshes nothing — a delegate has no ConfigType to read', async () => {
    const store = usePendingStore();

    dispatchDrift(messageQueueFrame(null, 3, 'delegate:alice:1'));
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(queueGetMock).not.toHaveBeenCalled();
    expect(store.byType).toEqual({});
  });

  it('a response from an older read landing late never overwrites a newer one', async () => {
    const store = usePendingStore();
    const older = [queued({ message: 'older' })];
    const newer = [queued({ message: 'newer' })];
    // Hold each read's resolution so the test controls which lands first.
    const resolvers: Array<(value: { success: true; result: { messages: ConversationQueuedMessage[] } }) => void> = [];
    queueGetMock.mockImplementation(() => new Promise((resolve) => { resolvers.push(resolve); }));

    // Two signals back to back: the first read starts, then the second. Both
    // kick off their HTTP read synchronously, so both are in flight here.
    dispatchDrift(messageQueueFrame('user', 0));
    dispatchDrift(messageQueueFrame('user', 0));
    expect(resolvers).toHaveLength(2);

    // The NEWER read answers first...
    resolvers[1]({ success: true, result: { messages: newer } });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(store.byType['user']).toEqual(newer);

    // ...then the OLDER one answers late. It is stale and must be dropped.
    resolvers[0]({ success: true, result: { messages: older } });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(store.byType['user']).toEqual(newer);
  });
});
