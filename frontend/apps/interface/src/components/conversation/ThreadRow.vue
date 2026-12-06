<!-- One collapsed row on the thread list: a dot saying what the thread is doing
     and its label on a single line — a click (or
     Enter/Space) anywhere on the row opens the thread.
     It renders none of the thread's messages: those show in the open thread.
     It listens for nothing: working and done live on its own root as
     `data-working` / `data-done`, which turnDom stamps on mount and toggles in
     place, and the dot and the state words inside it read them from the
     stylesheet — one copy of those words is both the hover tooltip and the
     row's accessible name, so the row carries no aria-label. -->
<script setup lang="ts">
import { computed } from 'vue';
import { ConfigType, useAsksStore } from '@chalie/shared';
import type { ConversationTurnBlock } from '../../api/conversation';
import { useSessionStore } from '../../stores/session';
import { quotePreview } from '../../utils/quoteBlocks';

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

// The thread's one-line name: its gist label, else the clipped preview read
// as a line of its own, else a plain fallback.
const title = computed(() => props.block.gist || quotePreview(props.block.preview) || 'Conversation');

/** The thread open in the panel beside the list: this row is where a person
 *  already is, so it is marked current — the list says which of its rows the
 *  reading column is showing. (Getting back to the whole list is the logo in
 *  the nav.) */
const isCurrent = computed(
  () => session.panelThreadId === props.block.turn_id && session.panelType === props.type,
);

function open(): void {
  session.openThreadPanel(props.block.turn_id, props.type);
}
</script>

<template>
  <div
    class="thread-row"
    :class="{ 'thread-row--ask': hasAsk, 'thread-row--current': isCurrent }"
    role="button"
    tabindex="0"
    :data-turn-id="block.turn_id"
    :data-type="type"
    :aria-current="isCurrent ? 'true' : undefined"
    @click="open"
    @keydown.enter.prevent="open"
    @keydown.space.prevent="open"
  >
    <span class="thread-row__dot"><span class="thread-row__state"></span></span>
    <div class="thread-row__main">
      <div class="thread-row__top">
        <span class="thread-row__title">{{ title }}</span>
      </div>
    </div>
  </div>
</template>

<style lang="scss">
/* Global (not scoped): this row is mounted imperatively by turnDom, and the
   working/done state is stamped on its own root — read from here, no
   listener. */

.thread-row {
  display: grid;
  grid-template-columns: 12px 1fr;
  align-items: center;
  column-gap: 14px;
  // 3pt above and below the title's golden line (8pt × φ): the row is the
  // title's line and a breath, nothing more.
  padding: 3pt 8px 3pt 16px;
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

/* The row whose thread is open in the panel beside the list: the fill one
   step up, so the list names where the reader is. A fill, never a rule.
   (The accessible mark is the row's own aria-current.) */
.thread-row--current {
  background: var(--surface-2);
}

.thread-row--current .thread-row__title {
  color: var(--text);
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
  // 8pt on a golden line (φ ≈ 1.618): the list is an index, read at a glance.
  font-size: 8pt;
  line-height: 1.618;
  font-weight: 500;
  color: var(--muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

// The dot: nothing at all on a settled, already-seen thread; unseen a solid
// circle, working a blinking pink one, a row waiting on the person a steady
// pink one — ask wins over working, working over unseen. All of it is read off
// the turn's own root, which turnDom stamps and toggles in place. Content-box
// sizing keeps the padding outside the 7px box, widening the hover target to
// 12px; the fill stays clipped to the 7px circle inside it, and the state words
// in it are the tooltip, named by these same state selectors.
.thread-row__dot {
  position: relative;
  box-sizing: content-box;
  width: 7px;
  height: 7px;
  padding: 2.5px;
  justify-self: center;
  border-radius: 50%;
  background: transparent;
  background-clip: content-box;
}

.thread-row[data-done] .thread-row__dot {
  background-color: var(--text);
}

.thread-row[data-done] .thread-row__title {
  color: var(--text);
}

.thread-row[data-working] .thread-row__dot {
  background-color: var(--pink);
  animation: working 1.4s ease-in-out infinite;
}

// A row waiting on the person wears the working pink, steady rather than
// blinking.
.thread-row.thread-row--ask .thread-row__dot {
  background-color: var(--pink);
  animation: none;
}

// The row's state words, said once: in the accessibility tree they name the row
// ahead of its title, and on hover this same element becomes the tooltip bubble.
// Hidden the usual way — never display:none, which would drop it from the tree.
.thread-row__state {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
}

// Hovering the dot brings the words out of hiding, as a bubble just outside it —
// only on a row with a state, so a settled, already-seen row shows no bubble.
.thread-row:is([data-done], [data-working], .thread-row--ask) .thread-row__dot:hover .thread-row__state {
  width: auto;
  height: auto;
  overflow: visible;
  clip-path: none;
  left: calc(100% + 4px);
  top: 50%;
  translate: 0 -50%;
  z-index: 1;
  padding: 2px 6px;
  background: var(--surface-2);
  color: var(--text);
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  border-radius: var(--radius);
  pointer-events: none;
}

// The words, set by the same states as the fill, in the same order of
// precedence: ask over working, working over unseen. A settled, already-seen
// row has none, so it names no state.
.thread-row[data-done] .thread-row__state::before {
  content: 'Unread';
}

.thread-row[data-working] .thread-row__state::before {
  content: 'Working';
}

.thread-row.thread-row--ask .thread-row__state::before {
  content: 'Waiting on you';
}

@media (max-width: 600px) {
  .thread-row {
    grid-template-columns: 10px 1fr;
    column-gap: 10px;
    padding: 3pt 4px 3pt 12px;
  }
}
</style>
