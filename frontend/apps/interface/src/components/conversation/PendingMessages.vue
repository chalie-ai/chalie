<!-- One lane's waiting rows — the backend's server-side queue
     (stores/pending.ts): a message sent while the lane was busy, still
     waiting for it, by the person or by an agent. Each row renders exactly
     what it will become once the lane frees — the real user bubble in the
     same lead-row layout a turn's user row carries (one shared rule,
     utils/sendEcho's ECHO_ROW_STYLE); an agent's reply or message folds to
     its caption as its stored row does — with nothing added: no labels,
     controls, badges or styling of its own.
     A waiting row is not a turn: it carries no data-turn-id / data-type /
     data-working, so turnDom never reads it as one, and its day stays empty
     (the backend assigns the day key when the row lands). -->
<script setup lang="ts">
import { computed } from 'vue';
import type { ConversationMessage, ConversationQueuedMessage } from '../../api/conversation';
import { usePendingStore } from '../../stores/pending';
import { ECHO_ROW_STYLE } from '../../utils/sendEcho';
import UserBubble from './UserBubble.vue';

const props = defineProps<{
  type: string;
  threadId: number;
}>();

const pending = usePendingStore();

// The lane's rows, oldest first — the store has already kept out every
// other lane's.
const messages = computed<ConversationMessage[]>(() =>
  pending.laneFor(props.type, props.threadId).map((row, index) => asMessage(row, index)),
);

/** A waiting row, as the input row it will be: its own text, attachments,
 *  time and, on an agent's, which subagent it came from. The id is stable per (type, thread, position), so a refresh that
 *  keeps the row in place re-renders it in place. */
function asMessage(row: ConversationQueuedMessage, index: number): ConversationMessage {
  return {
    id: `queued-${props.type}-${props.threadId}-${index}`,
    role: 'user',
    content: row.message,
    attachments: row.attachments,
    timestamp: row.time,
    created_at: row.time,
    day: '',
    turn_id: null,
    reply_from: row.reply_from ?? null,
  };
}
</script>

<template>
  <div
    v-for="message in messages"
    :key="message.id"
    class="pending-message-row"
    :style="ECHO_ROW_STYLE"
  >
    <UserBubble :message="message" :collapsible="message.reply_from != null" />
  </div>
</template>
