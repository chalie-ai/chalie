<script setup lang="ts">
import type { ConversationMessage } from '../../api/conversation';
import { renderMarkup } from '../../composables/useMarkup';
import { hasReply, showsWork } from '../../utils/turnSteps';
import SegmentRenderer from './SegmentRenderer.vue';
import ThinkingAndCalls from './ThinkingAndCalls.vue';

defineProps<{
  message: ConversationMessage | null;
  repliesLate?: boolean;
}>();
</script>

<template>
  <div
    class="speech-form speech-form--chalie"
    :data-transcript-row-id="message?.id"
  >
    <template v-if="message && hasReply(message)">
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
.chalie-markup {
  overflow-wrap: break-word;
  position: relative;
  z-index: 2;
  font-size: var(--read-fs, var(--fs-body));
  line-height: var(--read-lh, 1.55);
}

.chalie-markup p {
  margin: 0 0 var(--read-gap, 0.75em);
}

.chalie-markup > :last-child {
  margin-bottom: 0;
}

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

.chalie-markup img {
  max-width: 100%;
  height: auto;
}

.chalie-table {
  max-width: 100%;
  overflow-x: auto;
  border-radius: var(--radius-card);
  margin: var(--read-gap, 0) 0;
}

.chalie-markup table {
  width: 100%;
  border-collapse: collapse;
  border: none;
}

.chalie-markup th,
.chalie-markup td {
  padding: var(--read-gap-sm, 10px) var(--read-cell-x, 16px);
  text-align: left;
}

.chalie-markup th {
  font-size: var(--fs-mono);
  font-weight: 500;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--muted);
}

.chalie-markup th:first-child,
.chalie-markup td:first-child {
  white-space: nowrap;
}

.chalie-markup th.is-num,
.chalie-markup td.is-num {
  text-align: right;
  font-variant-numeric: tabular-nums;
}

.chalie-markup tbody tr:nth-child(even) {
  background: var(--surface-2);
}

@media (max-width: 600px) {
  .chalie-markup table,
  .chalie-markup tbody,
  .chalie-markup tr,
  .chalie-markup th,
  .chalie-markup td {
    display: block;
  }

  .chalie-markup thead {
    display: block;
    position: absolute;
    width: 1px;
    height: 1px;
    margin: 0;
    padding: 0;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .chalie-markup tbody tr {
    padding: var(--read-gap-sm, 10px) var(--read-cell-x, 16px);
    border-radius: var(--radius-card);
    background: var(--surface-2);
  }

  .chalie-markup tbody tr + tr {
    margin-top: var(--read-gap-sm, 10px);
  }

  .chalie-markup tbody th,
  .chalie-markup tbody td {
    padding: 0;
  }

  .chalie-markup th:first-child,
  .chalie-markup td:first-child {
    white-space: normal;
  }

  .chalie-markup td:first-child {
    font-size: var(--fs-body);
    font-weight: 600;
    color: var(--text);
  }

  .chalie-markup td:not(:first-child) {
    display: flex;
    align-items: baseline;
    gap: var(--space-sm, 8px);
    color: var(--muted);
  }

  .chalie-markup td:not(:first-child) > * {
    min-width: 0;
  }

  .chalie-markup td:not(:first-child)::before {
    content: attr(data-label);
    font-size: var(--fs-mono);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }

  .chalie-markup td.is-num {
    text-align: left;
    color: var(--pink-text);
  }
}
</style>
