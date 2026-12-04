<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { ChevronRight, FileText, Image as ImageIcon } from '@lucide/vue';
import type { ConversationAttachment, ConversationMessage } from '../../api/conversation';
import ImagePreviewModal from '../overlays/ImagePreviewModal.vue';
import { subagentKind } from '../../utils/delegateChannel';
import { parseQuoteBlocks } from '../../utils/quoteBlocks';
import QuoteBlocks from './QuoteBlocks.vue';

const props = withDefaults(defineProps<{
  message: ConversationMessage;
  /** Caption naming who wrote this row, when it isn't the user. */
  label?: string | null;
  /** A subagent's reply — starts folded to its caption, a click opens it, another folds it. */
  collapsible?: boolean;
}>(), { label: null, collapsible: false });

// A message may open with quote blocks; they render above its text, apart.
const parsed = computed(() => parseQuoteBlocks(props.message.content));

// File-only messages carry the '[File attached]' placeholder text — drop the
// empty bubble and let the attachment list stand on its own. A message of
// quote blocks alone has no text to show.
const showText = computed(() => {
  const { blocks, text } = parsed.value;
  if (blocks.length && !text) return false;
  return !(text === '[File attached]' && props.message.attachments?.length);
});

// A subagent's reply reads "Reply from <b>{name}</b> agent", and a message it
// sent while still working "Message from <b>{name}</b> agent": the name is the
// summary of the call that started it, or its type when the call had none —
// never its tool name or number. One whose call was purged names neither.
// A message another of the person's threads sent reads "Received message from
// <b>{summary}</b>", the sending thread's summary.
const fromThread = computed(() => props.message.reply_from?.kind === 'thread');
const replyName = computed(() => {
  const origin = props.message.reply_from;
  if (!origin) return null;
  const summary = origin.summary?.trim();
  if (fromThread.value) return summary || null;
  return summary || (origin.tool_name ? subagentKind(origin.tool_name).name : null);
});
const replyKind = computed(() => (props.message.reply_from?.kind === 'message' ? 'Message' : 'Reply'));

// A subagent's reply starts folded to its label; a click opens it, another folds it.
const open = ref(false);
const showBody = computed(() => !props.collapsible || open.value);

// Long messages collapse to a clamped 5-line preview with a show more/less toggle.
const textEl = ref<HTMLElement | null>(null);
const overflowing = ref(false);
const collapsed = ref(true);

function measure(): void {
  const el = textEl.value;
  if (!el) return;
  const lineHeight = Number.parseFloat(getComputedStyle(el).lineHeight) || 24;
  overflowing.value = el.scrollHeight > lineHeight * 5 + 1;
}

let resizeObserver: ResizeObserver | null = null;
onMounted(() => {
  void nextTick(measure);
  resizeObserver = new ResizeObserver(measure);
  if (textEl.value) resizeObserver.observe(textEl.value);
});
onBeforeUnmount(() => resizeObserver?.disconnect());
watch(
  () => props.message.content,
  () => {
    collapsed.value = true;
    void nextTick(measure);
  },
);

const previewSrc = ref<string | null>(null);
const previewAlt = ref('');

// Image → lightbox; document → download.
function openAttachment(att: ConversationAttachment): void {
  if (!att.url) return;
  if (att.is_image) {
    previewSrc.value = att.url;
    previewAlt.value = att.filename;
    return;
  }
  const a = document.createElement('a');
  a.href = att.url;
  a.download = att.filename || 'attachment';
  a.rel = 'noopener';
  document.body.appendChild(a);
  a.click();
  a.remove();
}
</script>

<template>
  <div
    class="user-message"
    :class="{ 'user-message--collapsed': collapsible && !open }"
    :data-transcript-row-id="message.id"
    :data-speaker="message.speaker ?? undefined"
    :data-user-text="message.content"
  >
    <button
      v-if="collapsible"
      type="button"
      class="user-message__label user-message__label--toggle"
      :aria-expanded="open"
      @click="open = !open"
    >
      <ChevronRight class="user-message__chevron" :size="14" />
      <span v-if="fromThread && replyName">Received message from <b>{{ replyName }}</b></span>
      <span v-else-if="fromThread">Received message from another thread</span>
      <span v-else-if="replyName">{{ replyKind }} from <b>{{ replyName }}</b> agent</span>
      <span v-else>{{ replyKind }} from a subagent</span>
    </button>
    <span v-else-if="label" class="user-message__label">{{ label }}</span>

    <template v-if="parsed.blocks.length">
      <QuoteBlocks v-show="showBody" :blocks="parsed.blocks" />
      <div v-if="showText" v-show="showBody" class="user-message__divider" aria-hidden="true"></div>
    </template>

    <div
      v-if="showText"
      v-show="showBody"
      ref="textEl"
      class="user-text"
      :class="{ 'user-text--clamped': overflowing && collapsed }"
    >
      {{ parsed.text }}
    </div>

    <button
      v-if="showText && overflowing"
      v-show="showBody"
      type="button"
      class="user-text__toggle"
      @click="collapsed = !collapsed"
    >
      {{ collapsed ? 'show more' : 'show less' }}
    </button>

    <!-- Attachments rendered from the API model directly. -->
    <ul v-if="message.attachments && message.attachments.length" v-show="showBody" class="user-attachments">
      <li v-for="att in message.attachments" :key="att.filename">
        <button type="button" class="user-attachments__item" @click="openAttachment(att)">
          <component
            :is="att.is_image ? ImageIcon : FileText"
            class="user-attachments__icon"
            :size="16"
          />
          <span class="user-attachments__name">{{ att.filename || 'attachment' }}</span>
        </button>
      </li>
    </ul>

    <ImagePreviewModal
      v-if="previewSrc"
      :src="previewSrc"
      :alt="previewAlt"
      @close="previewSrc = null"
    />
  </div>
</template>
