<!-- One collapsed row on the thread list: the thread's label, the person's
     opening line, the time and its archive control — a click (or
     Enter/Space) anywhere but that control opens the thread.
     It renders none of the thread's messages: those show in the open thread.
     It listens for nothing: working and done live on its own root as
     `data-working` / `data-done`, which turnDom stamps on mount and toggles in
     place, and the dot and status read them from the stylesheet. -->
<script setup lang="ts">
import { computed } from 'vue';
import { ConfigType, useAsksStore } from '@chalie/shared';
import type { ConversationTurnBlock } from '../../api/conversation';
import { useSessionStore } from '../../stores/session';
import { quotePreview } from '../../utils/quoteBlocks';
import ArchiveButton from './ArchiveButton.vue';

const props = withDefaults(
  defineProps<{ block: ConversationTurnBlock; type?: string }>(),
  { type: ConfigType.USER },
);

const session = useSessionStore();
const asks = useAsksStore();

/** This turn's open permission ask, question or sign-in code ask, if any: the
 *  first queued one whose `origin` names this turn's (turn_id, type)
 *  identity — the same pair the turn's live line matches its card on. */
const hasAsk = computed<boolean>(() =>
  asks.inline.some(
    (a) => a.data.origin?.turn_id === props.block.turn_id && a.data.origin.type === props.type,
  ),
);

/** The row this one stands in for: the turn's first user row — the
 *  person's opening words — else the turn's first row. The snippet and the
 *  time both read off it. */
const lead = computed(() => {
  const messages = props.block.messages;
  return messages.find((m) => m.role === 'user') ?? messages[0] ?? null;
});

// The thread's one-line name: its gist label, else the clipped preview read
// as a line of its own, else a plain fallback.
const title = computed(() => props.block.gist || quotePreview(props.block.preview) || 'Conversation');

// The opening line's text, cut to one line by the stylesheet.
const snippet = computed(() => (lead.value?.content ?? '').trim());

// The same field the chat's bubble footer shows as a message's time — the
// backend localizes it, so no client-side formatting.
const time = computed(() => lead.value?.timestamp ?? '');

function open(): void {
  session.openThreadPanel(props.block.turn_id, props.type);
}
</script>

<template>
  <div
    class="thread-row"
    :class="{ 'thread-row--ask': hasAsk }"
    role="button"
    tabindex="0"
    :data-turn-id="block.turn_id"
    :data-type="type"
    :aria-label="title"
    @click="open"
    @keydown.enter.prevent="open"
    @keydown.space.prevent="open"
  >
    <i class="thread-row__dot" aria-hidden="true"></i>
    <div class="thread-row__main">
      <div class="thread-row__top">
        <span class="thread-row__title">{{ title }}</span>
        <span class="thread-row__status">{{ hasAsk ? 'needs you' : '' }}</span>
      </div>
      <div class="thread-row__snippet">{{ snippet }}</div>
    </div>
    <div class="thread-row__side">
      <span class="thread-row__time">{{ time }}</span>
      <ArchiveButton :turn-id="block.turn_id" :type="type" :archived="!!block.archived" />
    </div>
  </div>
</template>

<style lang="scss">
/* Global (not scoped): this row is mounted imperatively by turnDom, and the
   working/done state is stamped on its own root — read from here, no
   listener. */

.thread-row {
  display: grid;
  grid-template-columns: 12px 1fr auto;
  align-items: center;
  column-gap: 14px;
  padding: 12px 8px 12px 16px;
  background: var(--surface);
  border-radius: var(--radius-card);
  cursor: pointer;
}

.thread-row:hover {
  background: var(--surface-2);
}

.thread-row:focus-visible {
  outline: 1.5px solid var(--muted);
}

.thread-row__main {
  min-width: 0;
}

.thread-row__top {
  display: flex;
  align-items: baseline;
  gap: 8px;
  min-width: 0;
}

.thread-row__title {
  flex: 1;
  min-width: 0;
  font-weight: 500;
  color: var(--muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

// "needs you" — or "working…" appended from the turn root's state, which
// this row does not listen for.
.thread-row__status {
  flex-shrink: 0;
  font-family: var(--font-mono);
  font-size: var(--fs-mono);
  color: var(--muted);
}

.thread-row__snippet {
  margin-top: 2px;
  color: var(--muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.thread-row__side {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.thread-row__time {
  font-family: var(--font-mono);
  font-size: var(--fs-mono);
  color: var(--muted);
  white-space: nowrap;
}

// The dot: idle a hollow marker, done a steady one, working a pink pulse —
// all read off the turn's own root, which turnDom stamps and toggles in
// place. Working wins over done; a row waiting on the person wins over both.
.thread-row__dot {
  width: 7px;
  height: 7px;
  justify-self: center;
  background: transparent;
  border: 1.5px solid var(--control);
}

.thread-row[data-done] .thread-row__dot {
  background: var(--text);
  border: 0;
}

.thread-row[data-done] .thread-row__title {
  color: var(--text);
}

.thread-row[data-working] .thread-row__dot {
  background: var(--pink);
  border: 0;
  animation: working 1.4s ease-in-out infinite;
}

// A row waiting on the person: the ask's colour stands in for the working
// pink, and its label says what it waits on.
.thread-row--ask .thread-row__status {
  color: var(--ask-text);
}

.thread-row.thread-row--ask .thread-row__dot {
  background: var(--ask);
  border: 0;
  animation: none;
}

// The working state's label, only when the row is not already saying what
// it waits on.
.thread-row[data-working]:not(.thread-row--ask) .thread-row__status::after {
  content: 'working…';
}

@media (max-width: 600px) {
  .thread-row {
    grid-template-columns: 10px 1fr auto;
    column-gap: 10px;
    padding: 10px 4px 10px 12px;
  }
}
</style>
