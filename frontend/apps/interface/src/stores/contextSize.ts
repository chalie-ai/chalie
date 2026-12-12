/**
 * Context-size store — keyed per (type, turnId).
 *
 * One number per thread: `context_size`, the share (0..1) of its context window
 * that the thread's last kept response used. The window itself is never sent to
 * the interface and never rescaled here — the backend measures it and pushes the
 * fraction.
 *
 * Two writers: the `context_size` turn signal the backend pushes whenever that
 * reading is written (routed here by `utils/driftDispatcher.ts::_dispatchTurnSignal`),
 * and every thread payload read over REST — `api/conversation.ts` seeds the map
 * from the thread list, a batch page and each turn block it fetches, so a thread
 * opened before any message shows its ring at once.
 *
 * Every entry is keyed `type:turnId`, so two docks on different threads never
 * interfere. `sizeFor` answers null for a thread with no reading, and for a null
 * `turnId` — the thread list's dock, where a message starts a NEW thread and
 * there is no thread to read. Null renders no meter, which is the intended state
 * for a thread that has spent nothing yet.
 */
import { ref } from 'vue';
import { defineStore } from 'pinia';

export const useContextSizeStore = defineStore('contextSize', () => {
  const byKey = ref<Record<string, number>>({});

  /** `type:turnId` — the cache key. */
  function keyOf(type: string, turnId: number): string {
    return `${type}:${turnId}`;
  }

  /** Write one thread's reading (0..1); null leaves no entry — the thread has no
   *  reading, so any entry it had is dropped rather than shown as a zero. */
  function set(type: string, turnId: number, value: number | null): void {
    const key = keyOf(type, turnId);
    if (value == null) delete byKey.value[key];
    else byKey.value[key] = value;
  }

  /** The reading this dock's own thread carries — 0..1, or null when it has none
   *  yet (including a null `turnId`, which names no thread). */
  function sizeFor(type: string, turnId: number | null): number | null {
    if (turnId == null) return null;
    return byKey.value[keyOf(type, turnId)] ?? null;
  }

  return {
    byKey,
    set,
    sizeFor,
  };
});
