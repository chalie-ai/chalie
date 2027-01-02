<script lang="ts">
const settingsSaves = new Map<string, Promise<void>>();
</script>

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
import { NEW_THREAD_ID, useSessionStore } from '../../stores/session';
import { useVoiceStore } from '../../stores/voice';
import { useDraftsStore } from '../../stores/drafts';
import { threadKey } from '../../utils/turnDom';
import { useContextSizeStore } from '../../stores/contextSize';
import { useCompactionStore } from '../../stores/compaction';
import { useSkillsStore } from '../../stores/skills';
import { splitSkillTokens } from '../../utils/skillTokens';
import { providers, system } from '../../api';
import type { ThreadSettings } from '../../api/system';
import type { Provider } from '../../api/providers';
import ImageAttachStrip from '../upload/ImageAttachStrip.vue';
import QuoteComposer from '../conversation/QuoteComposer.vue';
import {
  QUOTE_BLOCK_EVENT,
  encodeQuoteBlocks,
  type QuoteBlockEventDetail,
} from '../../utils/quoteBlocks';
import OffScreenAsks from './OffScreenAsks.vue';
import ProgressRing from '../shared/ProgressRing.vue';
import VoicePlayerDialog from '../voice/VoicePlayerDialog.vue';
import DictationOverlay from '../voice/DictationOverlay.vue';

const MAX_ATTACHMENTS = 10;

const props = withDefaults(
  defineProps<{ dockId: string; turnId?: number | null; type?: string; stoppable?: boolean }>(),
  { turnId: null, type: ConfigType.USER },
);

const dockKey = props.turnId == null ? 'main' : threadKey(props.turnId, props.type);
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

const { available: voiceAvailable, recorderState, dictating, recordingIn } = storeToRefs(voiceStore);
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
const providerId = ref<number | null>(null);
const canPick = ref(false);
const models = ref<Provider[] | null>(null);
const pickedProvider = computed(() => models.value?.find((m) => m.id === providerId.value) ?? models.value?.[0] ?? null);
const triggerLabel = computed(() => pickedProvider.value?.name ?? '');
const attachLimit = computed(() => Math.min(MAX_ATTACHMENTS, pickedProvider.value?.attach_limit ?? MAX_ATTACHMENTS));
const canAttach = computed(() => attachLimit.value > 0);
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
  '--effort-fill': `${shownIndex.value * 25}%`,
}));

const visible = computed(() => props.turnId != null || !session.threadOpen);
const files = computed(() => draft.files.slice(0, attachLimit.value));
const hasDraft = computed(
  () => draft.text.trim().length > 0 || draft.blocks.length > 0 || files.value.length > 0,
);

const recordingHere = computed(() => recorderState.value !== 'idle' && recordingIn.value === draft);
const dictatingHere = computed(() => dictating.value && recordingHere.value);
const showStop = computed(() => props.stoppable && !hasDraft.value && !recordingHere.value);
watch(showStop, () => {
  if (actionRef.value?.matches(':focus-visible')) textareaRef.value?.focus();
});

async function send(): Promise<void> {
  const panel = session.newThreadPanel(props.type);
  if (dictatingHere.value) await voiceStore.finishRecording();
  if (!hasDraft.value) return;
  textareaRef.value?.focus();

  const effort = startsThread ? level.value : undefined;
  const attached = files.value.map(({ file }) => file);
  const sent = await drafts.send(draft, async ({ text, blocks }) => {
    await settingsSaves.get(dockKey);
    return session.sendMessage(encodeQuoteBlocks(blocks, text.trim()), attached, threadId, props.type, panel, effort);
  });
  if (!sent) return;
  if (startsThread) level.value = 'medium';
  if (props.turnId == null) void loadSettings();
}

async function onSendOrStop(e: MouseEvent): Promise<void> {
  if (e.detail > 1) return;
  if (!showStop.value) return send();
  await session.requestStop(threadId, props.type);
  if (hasDraft.value) focusAtEnd();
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

function applySettings(settings: ThreadSettings): void {
  if (!startsThread) level.value = asLevel(settings.thinking_level);
  providerId.value = settings.provider_id;
  canPick.value = props.turnId != null || settings.thread_id != null;
}

async function loadSettings(): Promise<void> {
  canPick.value = false;
  await settingsSaves.get(dockKey);
  try {
    applySettings(await system.threadSettings(props.type, threadId));
  } catch (err) {
    console.warn('[InputDock] thread settings failed to load', err);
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

function saveSettings(provider: number, effort?: Level): void {
  const save = (settingsSaves.get(dockKey) ?? Promise.resolve()).then(async () => {
    const saved = await system
      .saveThreadSettings(props.type, threadId, { provider_id: provider, thinking_level: effort })
      .catch((err: unknown) => {
        console.warn('[InputDock] thread settings save failed', err);
        return null;
      });
    if (settingsSaves.get(dockKey) !== save) return;
    settingsSaves.delete(dockKey);
    if (saved) applySettings(saved);
    else await loadSettings();
  });
  settingsSaves.set(dockKey, save);
}

function pickModel(model: Provider): void {
  closeMenu();
  triggerRef.value?.focus();
  providerId.value = model.id;
  saveSettings(model.id);
}

function onEffortInput(e: Event): void {
  dragIndex.value = Number((e.target as HTMLInputElement).value);
}

function onEffortChange(e: Event): void {
  const chosen = dragIndex.value ?? Number((e.target as HTMLInputElement).value);
  dragIndex.value = null;
  const step = EFFORT_STEPS[chosen];
  level.value = step.level;
  if (startsThread) return;
  const id = providerId.value ?? pickedProvider.value?.id;
  if (id != null) saveSettings(id, step.level);
}

function onDocumentClick(e: MouseEvent): void {
  const wrap = selectWrapRef.value;
  if (menuOpen.value && !(wrap && e.composedPath().includes(wrap))) closeMenu();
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

function removeFile(index: number): void {
  draft.files.splice(index, 1);
  draft.notice = null;
}

function addFiles(picked: FileList | File[]): void {
  drafts.addFiles(draft, picked, attachLimit.value);
}

function focusAtEnd(): void {
  nextTick(() => {
    textareaRef.value?.focus();
    const el = textareaRef.value;
    if (el) el.selectionStart = el.selectionEnd = el.value.length;
  });
}

let _dockResizeObserver: ResizeObserver | null = null;

function deliverTranscript(transcript: string): void {
  const typed = draft.text.trimEnd();
  draft.text = typed ? `${typed} ${transcript}` : transcript;
  if (visible.value) focusAtEnd();
}

onMounted(() => {
  document.addEventListener(QUOTE_BLOCK_EVENT, onQuoteBlock);
  document.addEventListener('click', onDocumentClick);

  if (props.turnId == null && footerRef.value) {
    _dockResizeObserver = new ResizeObserver((entries) => {
      const box = entries[0]?.borderBoxSize?.[0];
      const h = box ? box.blockSize : (entries[0]?.contentRect.height ?? 0);
      if (h > 0) document.documentElement.style.setProperty('--dock-height', `${Math.ceil(h)}px`);
    });
    _dockResizeObserver.observe(footerRef.value);
  }

  void loadSettings();
  void loadModels();
  void skills.load();
});

onBeforeUnmount(() => {
  document.removeEventListener(QUOTE_BLOCK_EVENT, onQuoteBlock);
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
    v-show="visible"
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

    <output v-if="draft.notice" class="input-dock__notice">{{ draft.notice }}</output>

    <ImageAttachStrip
      :files="files"
      :can-attach="visible && canAttach"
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
          @click="voiceStore.toggleRecording(draft, deliverTranscript)"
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

        <DictationOverlay v-if="dictatingHere" />

        <div v-show="!dictatingHere" class="input-dock__field">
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
          :disabled="!showStop && !dictatingHere && !hasDraft"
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
