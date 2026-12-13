<template>
  <div class="dictation-overlay" role="status" aria-label="Listening">
    <div class="dictation-overlay__wave" aria-hidden="true">
      <span
        v-for="(level, index) in levels"
        :key="index"
        class="dictation-overlay__bar"
        :style="{ height: `${3 + level * 21}px` }"
      ></span>
    </div>
    <p ref="textEl" class="dictation-overlay__text" :class="{ 'dictation-overlay__text--idle': !liveText }">
      {{ liveText || 'Listening…' }}
    </p>
  </div>
</template>

<script setup lang="ts">
import { nextTick, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useVoiceStore } from '../../stores/voice';

const { levels, liveText } = storeToRefs(useVoiceStore());
const textEl = ref<HTMLElement | null>(null);

watch(liveText, () => {
  nextTick(() => {
    const el = textEl.value;
    if (el) el.scrollTop = el.scrollHeight;
  });
});
</script>

<style scoped lang="scss">
.dictation-overlay {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: var(--space-md);
  padding: 4px 6px;
}

.dictation-overlay__wave {
  flex: none;
  display: flex;
  align-items: center;
  gap: 2px;
  height: 24px;
}

.dictation-overlay__bar {
  width: 2px;
  min-height: 3px;
  border-radius: 1px;
  background: var(--text);
  transition: height 80ms linear;
}

.dictation-overlay__text {
  flex: 1;
  min-width: 0;
  margin: 0;
  max-height: calc(1.4em * 3);
  overflow-y: auto;
  color: var(--text);
  line-height: 1.4;
  overflow-wrap: anywhere;
  scrollbar-width: none;
}

.dictation-overlay__text::-webkit-scrollbar {
  display: none;
}

.dictation-overlay__text--idle {
  color: var(--muted);
}

@media (max-width: 600px) {
  .dictation-overlay__bar:nth-child(-n + 16) {
    display: none;
  }
}
</style>
