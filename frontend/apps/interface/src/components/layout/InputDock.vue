<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { Icon } from '@chalie/shared';
import { storeToRefs } from 'pinia';
import {
  ConfigType,
  QuestionCard,
  useAsksStore,
  useWaitClock,
  webPlatformAdapter,
} from '@chalie/shared';
import type { QuestionAsk } from '@chalie/shared';
import { on } from '../../composables/useEventBus';
import { NEW_THREAD_ID, useSessionStore } from '../../stores/session';
import { useVoiceStore } from '../../stores/voice';
import { useDraftsStore } from '../../stores/drafts';
import { useContextSizeStore } from '../../stores/contextSize';
import { useCompactionStore } from '../../stores/compaction';
import { useSkillsStore } from '../../stores/skills';
import { splitSkillTokens } from '../../utils/skillTokens';
import { providers, system } from '../../api';
import type { Provider } from '../../api/providers';
import ImageAttachStrip from '../upload/ImageAttachStrip.vue';
import QuoteComposer from '../conversation/QuoteComposer.vue';
import {
  QUOTE_BLOCK_EVENT,
  encodeQuoteBlocks,
  parseQuoteBlocks,
  type QuoteBlockEventDetail,
} from '../../utils/quoteBlocks';
import OffScreenAsks from './OffScreenAsks.vue';
import ProgressRing from '../shared/ProgressRing.vue';
import VoicePlayerDialog from '../voice/VoicePlayerDialog.vue';
import DictationOverlay from '../voice/DictationOverlay.vue';

const MAX_ATTACHMENTS = 10;

const props = withDefaults(
  defineProps<{ dockId: string; turnId?: number | null; type?: string; turnRunning?: boolean }>(),
  { turnId: null, type: ConfigType.USER },
);

const dockKey = props.turnId == null ? 'main' : `${props.type}:${props.turnId}`;
const threadId = props.turnId ?? NEW_THREAD_ID;
const startsThread = threadId === NEW_THREAD_ID;

const session = useSessionStore();
const drafts = useDraftsStore();
const draft = drafts.open(dockKey);
const voiceStore = useVoiceStore();
const contextSizes = useContextSizeStore();
const compaction = useCompactionStore();
const asks = useAsksStore();
const questions = computed<QuestionAsk[]>(() =>
  props.turnId == null
    ? []
    : asks.questions.filter(
        (q) => q.data.origin?.thread_id === props.turnId && q.data.origin.type === props.type,
      ),
);
const questionNow = useWaitClock(() => questions.value.length);

const { available: voiceAvailable, recorderState, dictating } = storeToRefs(voiceStore);
const percentShown = ref(false);

const EFFORT_STEPS = [
  { level: 'none', label: 'Off' },
  { level: 'low', label: 'Low' },
  { level: 'medium', label: 'Medium' },
  { level: 'high', label: 'High' },
  { level: 'max', label: 'Max' },
] as const;

const textareaRef = ref<HTMLTextAreaElement | null>(null);
const backdropRef = ref<HTMLElement | null>(null);
const actionRef = ref<HTMLButtonElement | null>(null);

const skills = useSkillsStore();
const skillTokens = computed(() => splitSkillTokens(draft.text, skills.names));

function syncBackdrop(): void {
  const apply = (): void => {
    const area = textareaRef.value;
    const backdrop = backdropRef.value;
    if (area && backdrop) backdrop.scrollTop = area.scrollTop;
  };
  apply();
  void nextTick(apply);
}

const fileInputRef = ref<HTMLInputElement | null>(null);

const footerRef = ref<HTMLElement | null>(null);

type Level = (typeof EFFORT_STEPS)[number]['level'];

const level = ref<Level>('medium');
const latestLevel = ref<Level>('medium');
const providerId = ref<number | null>(null);
const hasThread = ref(false);
const canPick = computed(() => props.turnId != null || hasThread.value);
const models = ref<Provider[] | null>(null);
const pickedProvider = computed(() => models.value?.find((m) => m.id === providerId.value) ?? models.value?.[0] ?? null);
const triggerLabel = computed(() => pickedProvider.value?.name ?? '');
const attachLimit = computed(() => Math.min(MAX_ATTACHMENTS, pickedProvider.value?.attach_limit ?? MAX_ATTACHMENTS));
const canAttach = computed(() => attachLimit.value > 0);
watch(attachLimit, (limit) => draft.files.splice(limit));
const contextSize = computed(() => contextSizes.sizeFor(props.type, props.turnId));
const percentUsed = computed(() => (contextSize.value == null ? null : Math.round(contextSize.value * 100)));
const compacting = computed(() => compaction.isRunning(props.type, props.turnId));
const ringLevel = computed(() => {
  const used = percentUsed.value ?? 0;
  if (used <= 50) return 'low';
  if (used <= 65) return 'mid';
  return 'high';
});

const menuOpen = ref(false);
const selectWrapRef = ref<HTMLDivElement | null>(null);
const triggerRef = ref<HTMLButtonElement | null>(null);
const menuRef = ref<HTMLDivElement | null>(null);

const effortIndex = computed(() => EFFORT_STEPS.findIndex((s) => s.level === level.value));
const effortStep = computed(() => EFFORT_STEPS[effortIndex.value]);
const dragIndex = ref<number | null>(null);
const shownIndex = computed(() => dragIndex.value ?? effortIndex.value);
const effortDisabled = computed(
  () => models.value == null || models.value.length === 0 || !canPick.value,
);
const effortStyle = computed(() => ({
  '--effort-color': `color-mix(in srgb, var(--pink) ${shownIndex.value * 25}%, var(--project-blue))`,
  '--effort-fill': `${shownIndex.value * 25}%`,
}));

const visible = computed(() => props.turnId != null || !session.threadOpen);
const hasDraft = computed(
  () => draft.text.trim().length > 0 || draft.blocks.length > 0 || draft.files.length > 0,
);

const showStop = computed(() => props.turnRunning && !hasDraft.value && recorderState.value === 'idle');
watch(showStop, () => {
  if (actionRef.value?.matches(':focus-visible')) textareaRef.value?.focus();
});

async function send(): Promise<void> {
  const panel = session.newThreadPanel(props.type);
  if (dictating.value) await voiceStore.toggleRecording();
  if (!hasDraft.value) return;
  const { text, blocks, files } = drafts.take(dockKey);
  textareaRef.value?.focus();

  await session.sendMessage(
    encodeQuoteBlocks(blocks, text.trim()), files.map(({ file }) => file), threadId, props.type, panel,
    startsThread ? level.value : undefined,
  );
  if (startsThread) level.value = 'medium';
  if (props.turnId == null) void loadSettings();
}

function onSendOrStop(e: MouseEvent): void {
  if (e.detail > 1) return;
  if (showStop.value) void session.requestStop(threadId, props.type);
  else void send();
}

function onTextareaKeydown(e: KeyboardEvent): void {
  if (e.key !== 'Enter' || e.shiftKey || e.isComposing) return;
  const desktop = globalThis.matchMedia?.('(hover: hover) and (pointer: fine)').matches;
  if (!desktop) return;
  e.preventDefault();
  void send();
}

function openFilePicker(): void {
  fileInputRef.value?.click();
}

function onFileInputChange(e: Event): void {
  const input = e.target as HTMLInputElement;
  if (input.files?.length) addFiles(input.files);
  input.value = '';
}

async function loadSettings(): Promise<void> {
  try {
    const r = await system.threadSettings(props.type, props.turnId ?? -1);
    latestLevel.value = asLevel(r.thinking_level);
    if (!startsThread) level.value = latestLevel.value;
    providerId.value = r.provider_id;
    hasThread.value = r.thread_id != null;
  } catch {
    level.value = 'medium';
  }
}

async function loadModels(): Promise<void> {
  try {
    models.value = await providers.available();
  } catch (err) {
    console.warn('[InputDock] model list failed to load', err);
  }
}

function asLevel(v: string): Level {
  return EFFORT_STEPS.some((s) => s.level === v) ? (v as Level) : 'medium';
}

function focusMenuRow(): void {
  void nextTick(() => {
    const rows = menuRef.value?.querySelectorAll<HTMLElement>('[role^="menuitem"]');
    const checked = menuRef.value?.querySelector<HTMLElement>('.active');
    (checked ?? rows?.[0])?.focus();
  });
}

function closeMenu(): void {
  menuOpen.value = false;
}

function toggleMenu(): void {
  if (menuOpen.value) return closeMenu();
  menuOpen.value = true;
  focusMenuRow();
}

function onMenuKeydown(e: KeyboardEvent): void {
  if (e.key === 'Escape') {
    e.stopPropagation();
    closeMenu();
    triggerRef.value?.focus();
    return;
  }
  if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
  e.preventDefault();
  const rows = Array.from(menuRef.value?.querySelectorAll<HTMLElement>('[role^="menuitem"]') ?? []);
  const at = rows.indexOf(document.activeElement as HTMLElement);
  const step = e.key === 'ArrowDown' ? 1 : -1;
  rows[(at + step + rows.length) % rows.length]?.focus();
}

async function pickModel(model: Provider): Promise<void> {
  closeMenu();
  triggerRef.value?.focus();
  const previous = providerId.value;
  providerId.value = model.id;
  const saved = await system
    .saveThreadSettings(props.type, props.turnId ?? -1, { provider_id: model.id, thinking_level: startsThread ? latestLevel.value : level.value })
    .catch((err: unknown) => {
      console.warn('[InputDock] model save failed', err);
      return null;
    });
  if (!saved && providerId.value === model.id) providerId.value = previous;
}

function onEffortInput(e: Event): void {
  dragIndex.value = Number((e.target as HTMLInputElement).value);
}

async function onEffortChange(e: Event): Promise<void> {
  const chosen = dragIndex.value ?? Number((e.target as HTMLInputElement).value);
  dragIndex.value = null;
  const step = EFFORT_STEPS[chosen];
  const previous = level.value;
  level.value = step.level;
  if (startsThread) return;
  const id = providerId.value ?? pickedProvider.value?.id;
  if (id == null) return;
  const saved = await system
    .saveThreadSettings(props.type, props.turnId ?? -1, { provider_id: id, thinking_level: step.level })
    .catch((err: unknown) => {
      console.warn('[InputDock] effort save failed', err);
      return null;
    });
  if (!saved && level.value === step.level) level.value = previous;
}

function onDocumentClick(e: MouseEvent): void {
  const wrap = selectWrapRef.value;
  if (menuOpen.value && !(wrap && e.composedPath().includes(wrap))) closeMenu();
}

function onTurnInterrupted(e: Event): void {
  const detail = (e as CustomEvent<{ text: string; turnId: number }>).detail;
  if (detail.turnId !== props.turnId) return;
  Object.assign(draft, parseQuoteBlocks(detail.text));
  focusAtEnd();
}

function onQuoteBlock(e: Event): void {
  const detail = (e as CustomEvent<QuoteBlockEventDetail>).detail;
  if (detail.dockId !== props.dockId) return;
  draft.blocks.push(detail.block);
  focusAtEnd();
}

function removeBlock(index: number): void {
  draft.blocks.splice(index, 1);
  textareaRef.value?.focus();
}

function addFiles(files: FileList | File[]): void {
  drafts.addFiles(dockKey, files, attachLimit.value);
}

function removeFile(index: number): void {
  draft.files.splice(index, 1);
  draft.notice = null;
}

function focusAtEnd(): void {
  nextTick(() => {
    textareaRef.value?.focus();
    const el = textareaRef.value;
    if (el) el.selectionStart = el.selectionEnd = el.value.length;
  });
}

let _dockResizeObserver: ResizeObserver | null = null;

let _unsubVoiceTranscript: (() => void) | null = null;
let _voiceSessionFocused = false;

watch(recorderState, (state) => {
  if (state === 'recording') _voiceSessionFocused = false;
});

function onVoiceTranscript({ text: transcript }: { text: string }): void {
  if (!visible.value) return;
  const typed = draft.text.trimEnd();
  draft.text = typed ? `${typed} ${transcript}` : transcript;
  nextTick(() => {
    const el = textareaRef.value;
    if (!el) return;
    if (!_voiceSessionFocused) {
      el.focus();
      _voiceSessionFocused = true;
    }
    el.selectionStart = el.selectionEnd = el.value.length;
  });
}

onMounted(() => {
  document.addEventListener('session:turn-interrupted', onTurnInterrupted);
  document.addEventListener(QUOTE_BLOCK_EVENT, onQuoteBlock);
  _unsubVoiceTranscript = on('chalie:voice-transcript', onVoiceTranscript);
  document.addEventListener('click', onDocumentClick);

  if (props.turnId == null && footerRef.value) {
    _dockResizeObserver = new ResizeObserver((entries) => {
      const box = entries[0]?.borderBoxSize?.[0];
      const h = box ? box.blockSize : (entries[0]?.contentRect.height ?? 0);
      if (h > 0) document.documentElement.style.setProperty('--dock-height', `${Math.ceil(h)}px`);
    });
    _dockResizeObserver.observe(footerRef.value);
  }

  void loadSettings().then(loadModels);
  void skills.load();
});

onBeforeUnmount(() => {
  document.removeEventListener('session:turn-interrupted', onTurnInterrupted);
  document.removeEventListener(QUOTE_BLOCK_EVENT, onQuoteBlock);
  _unsubVoiceTranscript?.();
  document.removeEventListener('click', onDocumentClick);
  if (props.turnId == null) {
    _dockResizeObserver?.disconnect();
    _dockResizeObserver = null;
    document.documentElement.style.removeProperty('--dock-height');
  }
  if (props.turnId == null) voiceStore.destroyRecorder();
});
</script>

<template>
  <footer
    :id="dockId"
    ref="footerRef"
    class="input-dock"
    :class="{ 'input-dock--inline': turnId != null }"
  >
    <QuestionCard
      v-if="turnId != null"
      :questions="questions"
      :now="questionNow"
    />

    <OffScreenAsks v-if="visible" />

    <p v-if="draft.notice" class="input-dock__notice" role="status">{{ draft.notice }}</p>

    <ImageAttachStrip
      v-if="visible"
      :files="draft.files"
      :can-attach="canAttach"
      @add="addFiles"
      @remove="removeFile"
    />

    <QuoteComposer :blocks="draft.blocks" @remove="removeBlock" />

    <VoicePlayerDialog :dock-scope="turnId" />

    <div class="input-dock__outer">
      <div class="input-dock__inner">
        <button
          v-if="voiceAvailable"
          id="voiceRecBtn"
          class="btn-icon voice-rec-btn"
          aria-label="Record voice message"
          :data-state="recorderState"
          @click="voiceStore.toggleRecording()"
        >
          <Icon name="mic" class="voice-rec-btn__mic" :size="16" />
          <span class="voice-rec-btn__dot" aria-hidden="true"></span>
          <span class="voice-rec-btn__spinner" aria-hidden="true"></span>
        </button>

        <button
          v-if="canAttach"
          id="attachBtn"
          class="btn-action btn-action--attach"
          aria-label="Attach"
          @click="openFilePicker"
        >
          <Icon name="plus" :size="16" />
        </button>

        <DictationOverlay v-if="dictating" />

        <div v-show="!dictating" class="input-dock__field">
          <div ref="backdropRef" class="input-dock__backdrop" aria-hidden="true">
            <template v-for="(part, index) in skillTokens" :key="index">
              <mark v-if="part.skill" class="skill-token">{{ part.text }}</mark>
              <template v-else>{{ part.text }}</template>
            </template>{{ '\n' }}
          </div>
          <textarea
            id="chatInput"
            ref="textareaRef"
            v-model="draft.text"
            class="input-dock__textarea"
            :aria-label="startsThread ? 'Start a new thread' : 'Reply in thread'"
            placeholder="Message Chalie"
            rows="1"
            @keydown="onTextareaKeydown"
            @focus="skills.ensureLoaded()"
            @scroll="syncBackdrop"
            @input="syncBackdrop"
          ></textarea>
        </div>

        <button
          ref="actionRef"
          class="btn-action btn-action--send"
          type="button"
          :aria-label="showStop ? 'Stop and undo' : 'Send message'"
          :title="showStop ? 'Stop & undo' : undefined"
          :disabled="!showStop && !dictating && !hasDraft"
          @click="onSendOrStop"
        >
          <Icon :name="showStop ? 'circle-stop' : 'send'" :size="16" />
        </button>
      </div>
    </div>

    <div class="dock-controls">
      <div v-if="models?.length !== 1" ref="selectWrapRef" class="model-select">
        <button
          v-if="models?.length === 0"
          id="modelTrigger"
          class="model-select__trigger"
          type="button"
          @click="webPlatformAdapter.openBrain()"
        >
          <span class="model-select__swirl" aria-hidden="true"></span>
          <span class="model-select__value">Add a model</span>
        </button>
        <button
          v-else
          id="modelTrigger"
          ref="triggerRef"
          class="model-select__trigger"
          type="button"
          :aria-expanded="menuOpen"
          :disabled="models == null || !canPick"
          @click.stop="toggleMenu"
        >
          <span class="model-select__swirl" aria-hidden="true"></span>
          <span id="modelLabel" class="model-select__value">{{ triggerLabel }}</span>
          <Icon name="chevron-down" :size="16" style="opacity: 0.6" />
        </button>
        <div
          v-if="menuOpen"
          id="modelMenu"
          ref="menuRef"
          class="menu-panel model-select__menu"
          role="menu"
          aria-label="Models"
          @keydown="onMenuKeydown"
        >
          <button
            v-for="model in models"
            :key="model.id"
            class="menu-item model-select__item"
            :class="model.id === providerId ? ['active', 'menu-item--current'] : null"
            :data-model="model.id"
            type="button"
            role="menuitem"
            @click="pickModel(model)"
          >
            <span class="model-select__name">{{ model.name }}</span>
          </button>
        </div>
      </div>
      <label class="effort" :style="effortStyle">
        <span class="effort__label">Effort</span>
        <input
          id="effortSlider"
          class="effort__range"
          type="range"
          min="0"
          max="4"
          step="1"
          :value="shownIndex"
          aria-label="Effort"
          :aria-valuetext="effortStep.label"
          :title="`Effort: ${effortStep.label}`"
          :disabled="effortDisabled"
          @input="onEffortInput"
          @change="onEffortChange"
        />
        <span class="effort__value" aria-hidden="true">
          <span
            v-for="(step, i) in EFFORT_STEPS"
            :key="step.level"
            class="effort__value-item"
            :class="{ 'effort__value-item--active': i === shownIndex }"
            >{{ step.label }}</span
          >
        </span>
      </label>
      <div v-if="compacting" class="context-ring context-ring__meter" role="status">
        <span class="context-ring__loader" aria-hidden="true" />
        <span class="context-ring__compacting">compacting...</span>
      </div>
      <div v-else-if="percentUsed != null" class="context-ring">
        <div
          id="contextDisplay"
          class="context-ring__meter"
          :class="[`context-ring--${ringLevel}`, { 'context-ring--open': percentShown }]"
          role="meter"
          aria-label="Context used"
          aria-valuemin="0"
          aria-valuemax="100"
          :aria-valuenow="percentUsed"
        >
          <ProgressRing :percent="percentUsed" />
          <span class="context-ring__label">{{ percentUsed }}%</span>
        </div>
        <button
          type="button"
          class="context-ring__toggle"
          aria-label="Show the percentage"
          :aria-pressed="percentShown"
          @click="percentShown = !percentShown"
        />
      </div>
    </div>

    <input
      id="attachFileInput"
      ref="fileInputRef"
      type="file"
      aria-label="Attach file"
      multiple
      hidden
      @change="onFileInputChange"
    />
  </footer>
</template>
