<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { nextTick, onMounted, onUnmounted, ref, useId } from 'vue';

const props = defineProps<{ text?: string }>();

const EDGE = 8;

const popId = useId();
const wrap = ref<HTMLElement | null>(null);
const pop = ref<HTMLElement | null>(null);
const isOpen = ref(false);
const pos = ref({ top: 0, left: 0 });

async function toggle(): Promise<void> {
  if (isOpen.value) {
    close();
    return;
  }
  const btn = wrap.value?.getBoundingClientRect();
  if (!btn) return;
  isOpen.value = true;
  await nextTick();
  const el = pop.value;
  if (!el) return;
  const maxLeft = window.innerWidth - el.offsetWidth - EDGE;
  const below = btn.bottom + 6;
  const fits = below + el.offsetHeight <= window.innerHeight - EDGE;
  const top = fits ? below : Math.max(EDGE, btn.top - 6 - el.offsetHeight);
  pos.value = { top, left: Math.max(EDGE, Math.min(btn.left, maxLeft)) };
}

function close(): void {
  isOpen.value = false;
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
  document.addEventListener('scroll', close, true);
  window.addEventListener('resize', close);
});

onUnmounted(() => {
  document.removeEventListener('pointerdown', onPointerDown);
  document.removeEventListener('keydown', onKeyDown);
  document.removeEventListener('scroll', close, true);
  window.removeEventListener('resize', close);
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
      :style="{ top: `${pos.top}px`, left: `${pos.left}px` }"
    >
      <template v-if="props.text">{{ props.text }}</template>
      <slot v-else />
    </span>
  </span>
</template>

<style scoped>
.info-tip {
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
  position: fixed;
  z-index: 100;
  width: max-content;
  max-width: min(320px, calc(100vw - 16px));
  padding: 10px 16px;
  border-radius: var(--radius-card);
  background: var(--text);
  color: var(--bg);
  font-family: var(--font-ui);
  font-size: var(--fs-body);
  font-weight: 400;
  line-height: 1.5;
  letter-spacing: normal;
  text-transform: none;
  text-align: left;
}
</style>
