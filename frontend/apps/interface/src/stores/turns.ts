import { ref } from 'vue';
import { defineStore } from 'pinia';
import { conversation as convoApi } from '../api/conversation';
import type { ConversationTurn } from '../api/conversation';
import { preloadRichCards } from '../components/rich/richRegistry';
import { clearLiveTurnsForToolCallsResolved, dropSettledLiveText } from '../utils/liveActTrail';

export const useTurnsStore = defineStore('turns', () => {
  const byId = ref<Record<number, ConversationTurn>>({});
  const failed = ref<Record<number, true>>({});
  const shown = new Map<number, number>();
  const sent = new Map<number, number>();
  let seq = 0;

  async function load(turnId: number, feed: string): Promise<ConversationTurn | null> {
    const mine = ++seq;
    sent.set(turnId, mine);
    try {
      const turn = await convoApi.turn(turnId);
      await preloadRichCards(turn.messages.flatMap((m) => m.segments ?? []));
      if (sent.get(turnId) !== mine) return turn;
      delete failed.value[turnId];
      if (shown.has(turnId)) byId.value[turnId] = turn;
      dropSettledLiveText(feed, turn.thread_id);
      clearLiveTurnsForToolCallsResolved(
        feed,
        turn.thread_id,
        turn.messages.some((m) => m.tool_calls?.length),
      );
      return turn;
    } catch (err) {
      if (sent.get(turnId) === mine && shown.has(turnId)) failed.value[turnId] = true;
      console.warn('[turns] read failed for turn', turnId, err);
      return null;
    }
  }

  function isShown(turnId: number): boolean {
    return shown.has(turnId);
  }

  function show(turnId: number, feed: string): void {
    shown.set(turnId, (shown.get(turnId) ?? 0) + 1);
    if (byId.value[turnId] == null) void load(turnId, feed);
  }

  function hide(turnId: number): void {
    const left = (shown.get(turnId) ?? 1) - 1;
    if (left > 0) {
      shown.set(turnId, left);
      return;
    }
    shown.delete(turnId);
    sent.delete(turnId);
    delete byId.value[turnId];
    delete failed.value[turnId];
  }

  return { byId, failed, load, isShown, show, hide };
});
