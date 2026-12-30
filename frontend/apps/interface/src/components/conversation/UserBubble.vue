<script setup lang="ts">
import { Icon, withAccessToken } from '@chalie/shared';
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import type { ConversationAttachment, ConversationMessage } from '../../api/conversation';
import ImagePreviewModal from '../overlays/ImagePreviewModal.vue';
import { imageBasename, visionImageSrc, type VisionCall } from '../../utils/visionCalls';
import { subagentKind } from '../../utils/delegateChannel';
import { parseQuoteBlocks } from '../../utils/quoteBlocks';
import { hasSkillCandidate, splitSkillTokens } from '../../utils/skillTokens';
import { useSkillsStore } from '../../stores/skills';
import QuoteBlocks from './QuoteBlocks.vue';

const props = withDefaults(
  defineProps<{
    message: ConversationMessage;
    label?: string | null;
    collapsible?: boolean;
    visionCalls?: VisionCall[];
  }>(),
  { label: null, collapsible: false, visionCalls: () => [] },
);

const parsed = computed(() => parseQuoteBlocks(props.message.content));

const skills = useSkillsStore();
if (hasSkillCandidate(parsed.value.text)) void skills.ensureLoaded();

const skillTokens = computed(() => splitSkillTokens(parsed.value.text, skills.names));

const showText = computed(() => {
  const { blocks, text } = parsed.value;
  if (blocks.length && !text) return false;
  return !(text === '[File attached]' && props.message.attachments?.length);
});

const SENDER_WORDS: Record<string, { word: string; unnamed: string }> = {
  schedule: { word: 'schedule', unnamed: 'a schedule' },
  subagent: { word: 'subagent', unnamed: 'a subagent' },
  outside_agent: { word: 'outside agent', unnamed: 'an outside agent' },
};

const fromThread = computed(() => props.message.reply_from?.kind === 'thread');
const sender = computed(
  () => SENDER_WORDS[props.message.reply_from?.kind ?? ''] ?? null,
);
const replyName = computed(() => {
  const origin = props.message.reply_from;
  if (!origin) return null;
  const summary = origin.summary?.trim();
  if (fromThread.value || sender.value) return summary || null;
  return summary || (origin.tool_name ? subagentKind(origin.tool_name).name : null);
});
const replyKind = computed(() =>
  props.message.reply_from?.kind === 'message' ? 'Message' : 'Reply',
);

const open = ref(false);
const showBody = computed(() => !props.collapsible || open.value);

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

const preview = ref<{ images: { src: string; alt?: string; video?: boolean }[]; index: number } | null>(null);

const PREVIEW_PREFIX = '/api/files/preview/';

function relativePath(url: string): string {
  const encoded = url.slice(PREVIEW_PREFIX.length);
  try {
    return decodeURIComponent(encoded);
  } catch {
    return encoded;
  }
}

const brokenThumbs = ref<Record<string, boolean>>({});
const unplayableVideos = ref<Record<string, boolean>>({});

function coveredByThumbnail(att: ConversationAttachment): boolean {
  if (!att.url.startsWith(PREVIEW_PREFIX)) return false;
  const relpath = relativePath(att.url);
  return props.visionCalls.some(
    (call) => call.image.endsWith(`/${relpath}`) && !unplayableVideos.value[call.id],
  );
}

const attachmentChips = computed<ConversationAttachment[]>(() =>
  (props.message.attachments ?? []).filter((att) => !coveredByThumbnail(att)),
);

function thumbFailed(call: VisionCall): boolean {
  return call.failed || (!call.video && brokenThumbs.value[call.id] === true);
}

function thumbLabel(call: VisionCall): string | undefined {
  const name = imageBasename(call.image);
  if (thumbFailed(call)) return `Vision failed on ${name}`;
  return call.video ? name : undefined;
}

function openVision(call: VisionCall): void {
  const shown = props.visionCalls.filter((one) => one.id === call.id || !thumbFailed(one));
  preview.value = {
    images: shown.map((one) => ({
      src: withAccessToken(visionImageSrc(one.id)),
      alt: imageBasename(one.image),
      video: one.video,
    })),
    index: shown.findIndex((one) => one.id === call.id),
  };
}

function openAttachment(att: ConversationAttachment): void {
  if (!att.url) return;
  if (att.is_image) {
    preview.value = { images: [{ src: withAccessToken(att.url), alt: att.filename }], index: 0 };
    return;
  }
  const a = document.createElement('a');
  a.href = withAccessToken(att.url);
  a.download = att.filename || 'attachment';
  a.rel = 'noopener';
  document.body.appendChild(a);
  a.click();
  a.remove();
}
</script>

<template>
  <div
    class="user-turn"
    :data-transcript-row-id="message.id"
    :data-speaker="message.speaker ?? undefined"
    :data-user-text="message.content"
  >
    <div class="user-message" :class="{ 'user-message--collapsed': collapsible && !open }">
      <button
        v-if="collapsible"
        type="button"
        class="user-message__label user-message__label--toggle"
        :aria-expanded="open"
        @click="open = !open"
      >
        <Icon name="chevron-right" class="user-message__chevron" :size="14" />
        <span v-if="fromThread && replyName"
          >Received message from <b>{{ replyName }}</b></span
        >
        <span v-else-if="fromThread">Received message from another thread</span>
        <span v-else-if="sender && replyName"
          >Received message from {{ sender.word }} <b>{{ replyName }}</b></span
        >
        <span v-else-if="sender">Received message from {{ sender.unnamed }}</span>
        <span v-else-if="replyName"
          >{{ replyKind }} from <b>{{ replyName }}</b> agent</span
        >
        <span v-else>{{ replyKind }} from a subagent</span>
      </button>
      <span v-else-if="label" class="user-message__label">{{ label }}</span>

      <QuoteBlocks v-if="parsed.blocks.length" v-show="showBody" :blocks="parsed.blocks" />

      <div
        v-if="showText"
        v-show="showBody"
        ref="textEl"
        class="user-text"
        :class="{ 'user-text--clamped': overflowing && collapsed }"
      >
        <template v-for="(part, index) in skillTokens" :key="index">
          <span v-if="part.skill" class="skill-token">{{ part.text }}</span>
          <template v-else>{{ part.text }}</template>
        </template>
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

      <ul v-if="attachmentChips.length" v-show="showBody" class="user-attachments">
        <li v-for="att in attachmentChips" :key="att.filename">
          <button type="button" class="user-attachments__item" @click="openAttachment(att)">
            <Icon
              :name="att.is_image ? 'image' : 'file-text'"
              class="user-attachments__icon"
              :size="16"
            />
            <span class="user-attachments__name">{{ att.filename || 'attachment' }}</span>
          </button>
        </li>
      </ul>
    </div>
    <ul v-if="visionCalls.length" v-show="showBody" class="user-vision">
      <li v-for="call in visionCalls" :key="call.id">
        <button
          type="button"
          class="user-vision__thumb"
          :class="{ 'user-vision__thumb--failed': thumbFailed(call) }"
          :aria-label="thumbLabel(call)"
          @click="openVision(call)"
        >
          <video
            v-if="call.video && !unplayableVideos[call.id]"
            muted
            preload="metadata"
            :src="withAccessToken(visionImageSrc(call.id))"
            @error="unplayableVideos[call.id] = true"
          />
          <span v-else-if="call.video" class="user-vision__placeholder"></span>
          <img
            v-else
            loading="lazy"
            :src="withAccessToken(visionImageSrc(call.id))"
            :alt="imageBasename(call.image)"
            @error="brokenThumbs[call.id] = true"
          />
          <Icon
            v-if="thumbFailed(call)"
            name="triangle-alert"
            class="user-vision__mark"
            :size="16"
          />
          <Icon
            v-else-if="call.video"
            name="play"
            class="user-vision__mark user-vision__mark--play"
            :size="14"
          />
        </button>
      </li>
    </ul>

    <ImagePreviewModal
      v-if="preview"
      :images="preview.images"
      :index="preview.index"
      @close="preview = null"
    />
  </div>
</template>
