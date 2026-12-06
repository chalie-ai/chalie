<!-- One lane's waiting rows — the backend's server-side queue
     (stores/pending.ts): a message sent while the lane was busy, still
     waiting for it, by the person or by an agent. Each row renders what it will
     become once the lane frees — the real user bubble in the same lead-row
     layout a turn's user row carries (one shared rule, utils/sendEcho's
     ECHO_ROW_STYLE); an agent's reply or message folds to its caption as its
     stored row does. It is not a turn yet, and it reads that way: the bubble is
     dimmed (`.user-message--queued`, 80%) while it waits, and the person's own
     row offers an Edit control underneath it. Edit rewrites the waiting text on
     the server (POST /api/threads/edit/<thread_id>) and in place: the bubble
     becomes a textarea holding the text, Enter (or Save) keeps it, Escape (or
     Cancel) drops it, Shift+Enter breaks a line inside it, and Save waits while
     the text is blank. An agent's waiting reply is dimmed the same way but is
     not the person's to rewrite, so it carries no control. A message the lane
     has already taken refuses the edit with a 409 — that turn started with the
     text as it was sent — which toasts and refetches rather than leaving a row
     on screen that no longer exists.
     A waiting row is not a turn: it carries no data-turn-id / data-type /
     data-working, so turnDom never reads it as one, and its day stays empty
     (the backend assigns the day key when the row lands). -->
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

/** What the surface says when the lane took the message mid-edit: the turn
 *  opened with the text as it was sent, and it is the assistant's to answer. */
const STARTED = 'It already started, so it can\'t be edited';

/** A queue row and the message it renders, kept together: the bubble's message
 *  shape is the input row the turn will carry, which drops whose row it is —
 *  and only the person's own is theirs to rewrite. */
interface WaitingRow {
  key: string;
  row: ConversationQueuedMessage;
  message: ConversationMessage;
}

// The lane's rows, oldest first — the store has already kept out every
// other lane's. Each is keyed by the message id, stable per (type, thread,
// position), so a refresh that keeps the row in place re-renders it in place,
// editor and all.
const rows = computed<WaitingRow[]>(() =>
  pending.laneFor(props.type, props.threadId).map((row, index) => {
    const message = asMessage(row, index);
    return { key: message.id, row, message };
  }),
);

/** The row being edited, by that key. One at a time: the lane's rows are few
 *  and the textarea replaces the bubble it belongs to. */
const editing = ref<string | null>(null);
const draft = ref('');
const editorRef = ref<HTMLTextAreaElement | HTMLTextAreaElement[] | null>(null);
let saving = false;

/** A waiting row, as the input row it will be: its own text, attachments, time
 *  and, on an agent's, which subagent it came from. The id is stable per
 *  (type, thread, position). */
function asMessage(row: ConversationQueuedMessage, index: number): ConversationMessage {
  return {
    id: `queued-${props.type}-${props.threadId}-${index}`,
    role: 'user',
    content: row.message,
    attachments: row.attachments,
    timestamp: row.time,
    created_at: row.time,
    turn_id: null,
    reply_from: row.reply_from ?? null,
  };
}

/** Only the person's own waiting message is theirs to rewrite — a schedule's
 *  fire or an agent's reply waits in the same lane, but the person does not
 *  speak for it. */
function editable(row: ConversationQueuedMessage): boolean {
  return row.role === 'user';
}

/** Open the row's bubble into a textarea holding its text. */
function startEdit(waiting: WaitingRow): void {
  editing.value = waiting.key;
  draft.value = waiting.row.message;
  void nextTick(() => editor()?.focus());
}

/** Give up the edit; the row goes back to being what it waits as. */
function cancel(): void {
  editing.value = null;
}

/** The editor's textarea. The ref sits inside the `v-for`, where Vue collects
 *  one entry per rendered row — and only one row is ever in edit mode. */
function editor(): HTMLTextAreaElement | null {
  const el = editorRef.value;
  return Array.isArray(el) ? (el[0] ?? null) : el;
}

/** Keep the edited text: the waiting row is rewritten in place on the server,
 *  then the lane's pending list refetched, so what stays dimmed on screen is
 *  the text the turn will open with. A 409 — the lane took the message while
 *  the person was typing — toasts why and refetches; any other refusal toasts
 *  its reason and leaves the editor open with its draft, so nothing typed is lost. */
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
// A message still waiting, not yet a turn: the bubble is the sent one, dimmed,
// so the lane reads as what has happened and what is about to.
.user-message--queued {
  opacity: 0.8;
}

// The bubble above its control: the bubble keeps the right-set layout the real
// one carries, and the control sits under it, at its edge.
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

// The editor takes the bubble's place: the same ground and corners, the text
// now editable rather than read.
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
