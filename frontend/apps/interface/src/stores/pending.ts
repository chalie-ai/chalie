/**
 * Pending-message store — the backend's server-side queue, keyed per type.
 *
 * The backend keeps every message sent while its lane was busy in a queue —
 * a lane is (type, thread_id), thread_id 0 a message that starts a new
 * thread, X a reply into thread X. One writer: `refresh`, fed by the `message_queue` turn signal
 * `utils/driftDispatcher.ts::_dispatchTurnSignal` routes here whenever a lane's
 * waiting messages change. A dock reads its lane's waiting rows through
 * `laneFor(type, threadId)` — oldest first, the person's and agents' alike.
 *
 * `refresh` replaces a type's rows wholesale from the API and is race-guarded
 * with a per-type request counter: a response from an older read that lands
 * late never overwrites a newer one. A failed read warns and keeps the last
 * known rows — the next signal (or the next read) corrects them.
 */
import { ref } from 'vue';
import { defineStore } from 'pinia';
import { conversation as convoApi } from '../api/conversation';
import type { ConversationQueuedMessage } from '../api/conversation';

export const usePendingStore = defineStore('pending', () => {
  /** A type's waiting rows, as last read from the backend — oldest first. */
  const byType = ref<Record<string, ConversationQueuedMessage[]>>({});
  /** Per-type read counter — plain bookkeeping, never read reactively. */
  const seqByType: Record<string, number> = {};

  /**
   * Re-read one type's waiting rows and replace them wholesale. A response
   * from an older request never overwrites a newer one, even when it lands
   * later.
   */
  async function refresh(type: string): Promise<void> {
    const seq = (seqByType[type] ?? 0) + 1;
    seqByType[type] = seq;
    let rows: ConversationQueuedMessage[];
    try {
      rows = await convoApi.queue(type);
    } catch (err) {
      console.warn('[pending] queue read failed for', type, err);
      return;
    }
    if (seqByType[type] !== seq) return;
    byType.value[type] = rows;
  }

  /**
   * One lane's (type, threadId) waiting rows, oldest first — the API lists
   * them so and `refresh` replaces the type's rows wholesale, so a plain
   * filter keeps that order. Every sender's rows wait here: the person's and
   * each agent's.
   */
  function laneFor(type: string, threadId: number): ConversationQueuedMessage[] {
    return (byType.value[type] ?? []).filter((row) => row.thread_id === threadId);
  }

  return { byType, refresh, laneFor };
});
