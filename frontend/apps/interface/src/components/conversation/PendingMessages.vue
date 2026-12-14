<script setup lang="ts">
import { computed, nextTick, ref } from 'vue';
import { HttpError } from '@chalie/shared';
import {
  conversation as convoApi,
  type ConversationMessage,
  type ConversationQueuedMessage,
} from '../../api/conversation';
import { usePendingStore } from '../../stores/pending';
import { ECHO_ROW_STYLE } from '../../utils/sendEcho';
import { showToast } from '../../utils/toast';
import UserBubble from './UserBubble.vue';

const props = defineProps<{
  type: string;
  threadId: number;
}>();

const pending = usePendingStore();

const STARTED = 'It already started, so it can\'t be edited';

interface WaitingRow {
  key: string;
  row: ConversationQueuedMessage;
  message: ConversationMessage;
}

const rows = computed<WaitingRow[]>(() =>
  pending.laneFor(props.type, props.threadId).map((row, index) => {
    const message = asMessage(row, index);
    return { key: message.id, row, message };
  }),
);

const editing = ref<string | null>(null);
const draft = ref('');
const editorRef = ref<HTMLTextAreaElement | HTMLTextAreaElement[] | null>(null);
let saving = false;

function asMessage(row: ConversationQueuedMessage, index: number): ConversationMessage {
  return {
    id: `queued-${props.type}-${props.threadId}-${index}`,
    role: 'user',
    content: row.message,
    attachments: row.attachments,
    timestamp: row.time,
    created_at: row.time,
    reply_from: row.reply_from ?? null,
  };
}

function editable(row: ConversationQueuedMessage): boolean {
  return row.role === 'user';
}

function startEdit(waiting: WaitingRow): void {
  editing.value = waiting.key;
  draft.value = waiting.row.message;
  void nextTick(() => editor()?.focus());
}

function cancel(): void {
  editing.value = null;
}

function editor(): HTMLTextAreaElement | null {
  const el = editorRef.value;
  return Array.isArray(el) ? (el[0] ?? null) : el;
}

async function save(): Promise<void> {
  const message = draft.value.trim();
  if (!message || saving) return;
  saving = true;
  try {
    await convoApi.editQueuedMessage(props.threadId, message, props.type);
    editing.value = null;
  } catch (err) {
    if (err instanceof HttpError && err.status === 409) {
      editing.value = null;
      showToast(STARTED);
    } else {
      showToast(err instanceof Error && err.message ? err.message : "The edit couldn't be saved");
    }
  } finally {
    saving = false;
    await pending.refresh(props.type);
  }
}
</script>

<template>
  <div
    v-for="waiting in rows"
    :key="waiting.key"
    class="pending-message-row"
    :style="ECHO_ROW_STYLE"
  >
    <div v-if="editing === waiting.key" class="pending-message-editor">
      <textarea
        ref="editorRef"
        class="pending-message-editor__text"
        aria-label="Rewrite the waiting message"
        :value="draft"
        @input="draft = ($event.target as HTMLTextAreaElement).value"
        @keydown.enter.exact.prevent="save()"
        @keydown.escape="cancel"
      ></textarea>
      <div class="pending-message-editor__actions">
        <button
          class="btn pending-message-editor__save"
          :disabled="!draft.trim()"
          @click="save()"
        >Save</button>
        <button class="pending-message-editor__cancel" @click="cancel">Cancel</button>
      </div>
    </div>
    <template v-else>
      <UserBubble
        class="user-message--queued"
        :message="waiting.message"
        :collapsible="waiting.message.reply_from != null"
      />
      <button
        v-if="editable(waiting.row)"
        class="pending-message__edit"
        aria-label="Edit the waiting message"
        @click="startEdit(waiting)"
      >Edit</button>
    </template>
  </div>
</template>

<style scoped lang="scss">
.user-message--queued {
  opacity: 0.8;
}

.pending-message__edit {
  display: block;
  margin: var(--space-xs) 0 0 auto;
  padding: 2px var(--space-sm);
  border: 0;
  border-radius: var(--radius);
  background: none;
  cursor: pointer;
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  letter-spacing: 0.01em;
  color: var(--muted);
}

.pending-message__edit:hover,
.pending-message__edit:focus-visible {
  background: var(--surface-2);
  color: var(--text);
}

.pending-message-editor {
  display: flex;
  flex-direction: column;
  gap: var(--space-xs);
  width: 100%;
}

.pending-message-editor__text {
  min-height: 88px;
  padding: var(--space-sm) var(--space-md);
  border: 0;
  border-radius: var(--radius-card);
  background: var(--surface-2);
  color: var(--text);
  font-family: var(--font-ui);
  font-size: var(--fs-body);
  line-height: 1.55;
  resize: vertical;
}

.pending-message-editor__actions {
  display: flex;
  align-items: center;
  gap: var(--space-sm);
  justify-content: flex-end;
}

.pending-message-editor__cancel {
  padding: 2px var(--space-sm);
  border: 0;
  border-radius: var(--radius);
  background: none;
  cursor: pointer;
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  color: var(--muted);
}

.pending-message-editor__cancel:hover {
  background: var(--surface-2);
  color: var(--text);
}
</style>
