<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { nextTick, onMounted, onUnmounted, ref, useId } from 'vue';

const props = defineProps<{ text?: string }>();

const EDGE = 8;

const popId = useId();
const wrap = ref<HTMLElement | null>(null);
const pop = ref<HTMLElement | null>(null);
const isOpen = ref(false);
const shift = ref(0);

async function toggle(): Promise<void> {
  if (isOpen.value) {
    close();
    return;
  }
  isOpen.value = true;
  await nextTick();
  const el = pop.value;
  if (!el) return;
  const over = el.getBoundingClientRect().right - window.innerWidth + EDGE;
  shift.value = over > 0 ? -over : 0;
}

function close(): void {
  isOpen.value = false;
  shift.value = 0;
}

function onPointerDown(event: PointerEvent): void {
  const target = event.target;
  if (!isOpen.value || !(target instanceof Node) || !wrap.value) return;
  if (!wrap.value.contains(target)) close();
}

function onKeyDown(event: KeyboardEvent): void {
  if (isOpen.value && event.key === 'Escape') close();
}

onMounted(() => {
  document.addEventListener('pointerdown', onPointerDown);
  document.addEventListener('keydown', onKeyDown);
});

onUnmounted(() => {
  document.removeEventListener('pointerdown', onPointerDown);
  document.removeEventListener('keydown', onKeyDown);
});
</script>

<template>
  <span ref="wrap" class="info-tip">
    <button
      type="button"
      class="info-tip-btn"
      aria-label="Help"
      title="Help"
      :aria-expanded="isOpen"
      :aria-controls="popId"
      @click="toggle"
    >
      <Icon name="info" :size="16" />
    </button>
    <span
      v-if="isOpen"
      :id="popId"
      ref="pop"
      class="info-tip-pop"
      role="tooltip"
      :style="{ transform: shift ? `translateX(${shift}px)` : undefined }"
    >
      <template v-if="props.text">{{ props.text }}</template>
      <slot v-else />
    </span>
  </span>
</template>

<style scoped>
.info-tip {
  position: relative;
  display: inline-flex;
  align-items: center;
}

.info-tip-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: var(--control-h);
  height: var(--control-h);
  padding: 0;
  border: none;
  border-radius: var(--radius);
  background: transparent;
  color: var(--muted);
  cursor: pointer;
}

.info-tip-btn:hover {
  color: var(--text);
  background: var(--cell);
}

.info-tip-pop {
  position: absolute;
  top: calc(100% + 6px);
  left: 0;
  z-index: 100;
  width: max-content;
  max-width: min(320px, 90vw);
  padding: 10px 16px;
  border-radius: var(--radius-card);
  background: var(--surface-2);
  color: var(--muted);
  font-family: var(--font-ui);
  font-size: var(--fs-body);
  font-weight: 400;
  line-height: 1.5;
  letter-spacing: normal;
  text-transform: none;
  text-align: left;
}
</style>
