<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed, inject, ref } from 'vue';
import type { ConversationMessage } from '../../api/conversation';
import { HAS_DOCK } from '../../utils/hasDock';
import { messagePlaintext } from '../../utils/speech';
import { formatElapsed } from '../../utils/time';
import { emit as busEmit } from '../../composables/useEventBus';
import { useVoiceTranscriptsStore } from '../../stores/voiceTranscripts';
import { voice } from '../../api/voice';

const props = withDefaults(defineProps<{
  message: ConversationMessage;
  durationMs?: number | null;
}>(), {
  durationMs: null,
});

const voiceStore = useVoiceTranscriptsStore();

const transcriptId = computed(() => Number(props.message.id));
const hasDock = inject(HAS_DOCK, computed(() => true));
const canSpeak = computed(
  () => hasDock.value && !!props.message.settled && Number.isFinite(transcriptId.value),
);

const voiceState = computed(() =>
  voiceStore.stateFor(transcriptId.value, props.message.voice_state ?? null),
);

const speakDisabled = computed(() => voiceState.value === 'pending' || voiceState.value === 'failed');
const speakLabel = computed(() => {
  if (voiceState.value === 'pending') return 'Preparing speech…';
  if (voiceState.value === 'failed') return 'Speech could not be generated for this message';
  return 'Read this message aloud';
});

const metaWrapRef = ref<HTMLDivElement | null>(null);
function dockScopeOfRow(): number | null {
  const scope = metaWrapRef.value?.closest<HTMLElement>('[data-dock-scope]')?.dataset.dockScope;
  return scope == null ? null : Number(scope);
}

async function onSpeak(): Promise<void> {
  if (speakDisabled.value) return;
  if (voiceState.value === 'ready') {
    busEmit('chalie:speak-message', {
      transcriptId: transcriptId.value,
      dockScope: dockScopeOfRow(),
    });
    return;
  }
  voiceStore.record(transcriptId.value, 'pending');
  try {
    const resp = await voice.transcript(transcriptId.value);
    if (resp.ok) {
      voiceStore.record(transcriptId.value, 'ready');
      busEmit('chalie:speak-message', {
        transcriptId: transcriptId.value,
        dockScope: dockScopeOfRow(),
      });
      return;
    }
    if (resp.status !== 202) voiceStore.record(transcriptId.value, 'failed');
  } catch (err) {
    console.error('[BubbleFooter] speech request failed:', err);
    voiceStore.forget(transcriptId.value);
  }
}

function onCopy(): void {
  const text = messagePlaintext(props.message);
  if (!navigator.clipboard) return;
  navigator.clipboard.writeText(text).catch(() => {
  });
}
</script>

<template>
  <div ref="metaWrapRef" class="speech-form__meta-wrap">
    <div class="speech-form__meta">
      <span class="speech-form__timestamp">{{ message.timestamp }}</span>

      <span v-if="durationMs && durationMs > 0">· {{ formatElapsed(durationMs) }}</span>

      <span class="speech-form__acts">
        <button
          v-if="canSpeak"
          class="speech-form__act-btn speech-form__act-btn--speak"
          :class="{
            'speech-form__act-btn--pending': voiceState === 'pending',
            'speech-form__act-btn--failed': voiceState === 'failed',
          }"
          :aria-label="speakLabel"
          :title="speakLabel"
          :disabled="speakDisabled"
          type="button"
          @click="onSpeak"
        >
          <Icon name="volume-2" :size="16" />
        </button>

        <button
          class="speech-form__act-btn speech-form__act-btn--copy"
          aria-label="Copy message"
          type="button"
          @click="onCopy"
        >
          <Icon name="copy" :size="16" />
        </button>
      </span>
    </div>
  </div>
</template>
