<!-- One step of Chalie's as a chat message: what it said, then its work —
     thinking and tool calls. Every step is this same block, the running one
     too, whose live work fills the `step` slot — with no row yet until a
     refetch returns it. -->
<script setup lang="ts">
import type { ConversationMessage } from '../../api/conversation';
import { renderMarkup } from '../../composables/useMarkup';
import { showsWork } from '../../utils/turnSteps';
import SegmentRenderer from './SegmentRenderer.vue';
import ThinkingAndCalls from './ThinkingAndCalls.vue';

defineProps<{
  message: ConversationMessage | null;
  /** The caller's subagents reply late (see `callMark`). */
  repliesLate?: boolean;
}>();
</script>

<template>
  <div
    class="speech-form speech-form--chalie"
    :data-transcript-row-id="message?.id"
  >
    <template v-if="message?.content.trim()">
      <SegmentRenderer
        v-if="message.segments && message.segments.length"
        :segments="message.segments"
      />
      <div
        v-else
        class="speech-form__text chalie-markup"
        v-html="renderMarkup(message.content)"
      />
    </template>
    <slot name="step">
      <ThinkingAndCalls v-if="message && showsWork(message)" :work="message" :replies-late="repliesLate" />
    </slot>
  </div>
</template>

<style lang="scss">
/*
 * Styles targeting v-html'd inner content (chalie-markup, chalie-code,
 * auto-linkified <a>) MUST be global — Vue scoped CSS does not
 * reach nodes injected by v-html. Structural bubble layout lives in conversation.scss.
 */
.chalie-markup {
  word-break: break-word;
  position: relative;
  z-index: 2;
  // The thread view's reading type — 16px on the golden-ratio line. The tokens
  // are scoped to .thread-panel (interface.scss); away from it the reply keeps
  // the app's own body type, which is what the page's body already sets.
  font-size: var(--read-fs, var(--fs-body));
  line-height: var(--read-lh, 1.55);
}

// One line of the reading scale between every block: paragraphs, lists, pre
// blocks, blockquotes, tables and rules all sit 26px apart. Whichever block ends
// the reply keeps its edge tight under the footer instead of owing a last line.
.chalie-markup p {
  margin: 0 0 var(--read-gap, 0.75em);
}

.chalie-markup > :last-child {
  margin-bottom: 0;
}

// The heading sits at one line of the measure (26px), lifted a full step above
// and set a quarter-line off the text below it.
.chalie-markup h1 {
  font-family: var(--font-ui);
  font-weight: 600;
  font-size: var(--read-h1-fs, var(--fs-title));
  letter-spacing: normal;
  line-height: var(--read-h1-lh, 1.3);
  margin: var(--read-gap-lg, var(--space-lg)) 0 var(--read-gap-sm, var(--space-sm));
}

.chalie-markup h1:first-child {
  margin-top: 0;
}

.chalie-markup a {
  color: var(--pink-text);
  text-decoration: underline;
  text-underline-offset: 2px;
}

.chalie-markup a:hover {
  color: var(--text);
}

.chalie-code,
.chalie-markup code {
  font-family: var(--font-mono);
  font-size: var(--read-code-fs, var(--fs-mono));
  background: var(--surface-2);
  padding: 0.1em 0.35em;
}

.chalie-markup pre {
  background: var(--surface-2);
  padding: var(--space-md);
  overflow-x: auto;
  margin: var(--read-gap, 0.75em) 0;
}

.chalie-markup pre code {
  background: none;
  padding: 0;
  font-size: var(--read-code-fs, var(--fs-mono));
}

.chalie-markup b {
  font-weight: 600;
  color: var(--text);
}

.chalie-markup i {
  font-style: italic;
  color: var(--muted);
}

.chalie-markup ul,
.chalie-markup ol {
  padding-left: 1.5em;
  margin: var(--read-gap, 0.5em) 0;
}

.chalie-markup ul {
  list-style: disc;
}

.chalie-markup ol {
  list-style: decimal;
}

// Items sit 6px apart — the tight step of the scale, so a list reads as one block.
.chalie-markup li {
  margin: 0;
}

.chalie-markup li + li {
  margin-top: var(--read-gap-xs, 0.4em);
}

.chalie-markup blockquote {
  margin: var(--read-gap, 0.75em) 0;
  padding: 0.25em 0 0.25em var(--space-md);
  color: var(--muted);
}

.chalie-markup hr {
  border: none;
  border-top: 1px solid var(--line);
  margin: var(--read-gap, var(--space-md)) 0;
}

// Nothing the reply embeds may be wider than the column it sits in. On a phone
// that column is the viewport less its gutters, and the page itself refuses
// horizontal scroll (interface.scss), so an oversized image or table is simply
// cut off. An image gives to the column's width and keeps its shape.
.chalie-markup img {
  max-width: 100%;
  height: auto;
}

// A table never outgrows the column either: its cells already wrap long words
// (the markup's own break-word), and one with too many columns to fit scrolls
// sideways inside the box useMarkup wraps it in, instead of pushing the page wider.
.chalie-table {
  max-width: 100%;
  overflow-x: auto;
  margin: var(--read-gap, 0) 0;
}

.chalie-markup table {
  width: 100%;
  border-collapse: collapse;
}

// Cells sit a quarter-line down and the scale's base step across (10 × 16);
// away from the reading column they keep their own tighter padding.
.chalie-markup th,
.chalie-markup td {
  padding: var(--read-gap-sm, 6px) var(--read-cell-x, 10px);
  text-align: left;
}

.chalie-markup thead,
.chalie-markup tbody tr:nth-child(even) {
  background: var(--surface-2);
}
</style>
