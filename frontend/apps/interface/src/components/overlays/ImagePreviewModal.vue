<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';

interface Image {
  src: string;
  alt?: string;
  video?: boolean;
}

interface Props {
  src?: string;
  alt?: string;
  images?: Image[];
  index?: number;
  maxW?: string;
  maxH?: string;
  fill?: boolean;
}

const props = withDefaults(defineProps<Props>(), {
  src: () => '',
  alt: () => 'attached',
  images: () => [],
  index: () => 0,
  maxW: () => '100%',
  maxH: () => '100%',
  fill: false,
});

const emit = defineEmits<{ close: [] }>();

const ratio = ref(0);

const images = computed<Image[]>(() =>
  props.images.length ? props.images : [{ src: props.src, alt: props.alt }],
);
const total = computed(() => images.value.length);

const current = ref(Math.min(Math.max(props.index, 0), total.value - 1));

const MAX_ZOOM = 5;
const zoom = ref({ scale: 1, x: 0, y: 0 });
const pointers = new Map<number, { x: number; y: number }>();

const fitBox = computed(() =>
  props.fill && ratio.value
    ? { width: `min(${props.maxW}, calc(${props.maxH} * ${ratio.value}))` }
    : { maxWidth: props.maxW, maxHeight: props.maxH },
);

const fitStyle = computed(() => ({
  ...fitBox.value,
  transform: `translate(${zoom.value.x}px, ${zoom.value.y}px) scale(${zoom.value.scale})`,
}));

function resetZoom(): void {
  zoom.value = { scale: 1, x: 0, y: 0 };
}

function pinchOf(): { mid: { x: number; y: number }; dist: number } {
  const [a, b] = [...pointers.values()];
  return {
    mid: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 },
    dist: Math.hypot(a.x - b.x, a.y - b.y),
  };
}

function onPointerDown(e: PointerEvent): void {
  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
}

function onPointerMove(e: PointerEvent): void {
  const last = pointers.get(e.pointerId);
  if (!last) return;
  const z = zoom.value;
  if (pointers.size === 2) {
    const before = pinchOf();
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    const after = pinchOf();
    if (!before.dist) return;
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const cx = rect.left + rect.width / 2 - z.x;
    const cy = rect.top + rect.height / 2 - z.y;
    const scale = Math.min(MAX_ZOOM, Math.max(1, z.scale * (after.dist / before.dist)));
    const k = scale / z.scale;
    zoom.value = {
      scale,
      x: before.mid.x - cx - k * (before.mid.x - cx - z.x) + (after.mid.x - before.mid.x),
      y: before.mid.y - cy - k * (before.mid.y - cy - z.y) + (after.mid.y - before.mid.y),
    };
    return;
  }
  pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
  if (pointers.size === 1 && z.scale > 1) {
    zoom.value = { ...z, x: z.x + e.clientX - last.x, y: z.y + e.clientY - last.y };
  }
}

function onPointerUp(e: PointerEvent): void {
  pointers.delete(e.pointerId);
  if (pointers.size === 0 && zoom.value.scale <= 1.01) resetZoom();
}

watch(current, () => {
  pointers.clear();
  resetZoom();
});

function onLoad(e: Event): void {
  const img = e.target as HTMLImageElement;
  if (img.naturalWidth && img.naturalHeight) ratio.value = img.naturalWidth / img.naturalHeight;
}

function go(step: number): void {
  if (total.value < 2) return;
  current.value = (current.value + step + total.value) % total.value;
}

function onKey(e: KeyboardEvent): void {
  if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
    if (total.value < 2 || e.target instanceof HTMLVideoElement) return;
    e.preventDefault();
    e.stopPropagation();
    go(e.key === 'ArrowRight' ? 1 : -1);
    return;
  }
  if (e.key !== 'Escape') return;
  e.stopPropagation();
  emit('close');
}
onMounted(() => window.addEventListener('keydown', onKey, true));
onBeforeUnmount(() => window.removeEventListener('keydown', onKey, true));
</script>

<template>
  <Teleport to="body">
    <div class="img-modal" role="dialog" aria-modal="true" @click.self="emit('close')">
      <button
        class="img-modal__close"
        type="button"
        aria-label="Close preview"
        @click="emit('close')"
      >
        <Icon name="x" :size="16" />
      </button>
      <button
        v-if="total > 1"
        class="img-modal__nav img-modal__nav--prev"
        type="button"
        aria-label="Previous image"
        @click="go(-1)"
      >
        <Icon name="chevron-left" :size="16" />
      </button>
      <button
        v-if="total > 1"
        class="img-modal__nav img-modal__nav--next"
        type="button"
        aria-label="Next image"
        @click="go(1)"
      >
        <Icon name="chevron-right" :size="16" />
      </button>
      <span v-if="total > 1" class="img-modal__position">{{ current + 1 }} / {{ total }}</span>
      <video
        v-if="images[current].video"
        :key="current"
        class="img-modal__video"
        :src="images[current].src"
        :aria-label="images[current].alt"
        :style="{ maxWidth: maxW, maxHeight: maxH }"
        controls
        autoplay
        playsinline
      />
      <img
        v-else
        :key="current"
        class="img-modal__img"
        :src="images[current].src"
        :alt="images[current].alt"
        :style="fitStyle"
        referrerpolicy="no-referrer"
        @load="onLoad"
        @pointerdown="onPointerDown"
        @pointermove="onPointerMove"
        @pointerup="onPointerUp"
        @pointercancel="onPointerUp"
      />
    </div>
  </Teleport>
</template>

<style scoped lang="scss">
.img-modal {
  position: fixed;
  inset: 0;
  z-index: 1200;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: var(--space-xl);
  background: var(--bg);
}

.img-modal__img {
  object-fit: contain;
  touch-action: none;
}

.img-modal__video {
  object-fit: contain;
}

.img-modal__close {
  position: absolute;
  z-index: 1;
  top: var(--space-md);
  right: var(--space-md);
  display: flex;
  align-items: center;
  justify-content: center;
  width: var(--control-h);
  height: var(--control-h);
  background: var(--surface-2);
  color: var(--text);
  cursor: pointer;

  &:hover {
    background: var(--cell);
  }

  &:active {
    translate: 0 1px;
  }
}

.img-modal__nav {
  position: absolute;
  z-index: 1;
  top: 50%;
  translate: 0 -50%;
  display: flex;
  align-items: center;
  justify-content: center;
  width: var(--control-h);
  height: var(--control-h);
  background: var(--surface-2);
  color: var(--text);
  cursor: pointer;

  &:hover {
    background: var(--cell);
  }

  &:active {
    translate: 0 calc(-50% + 1px);
  }
}

.img-modal__nav--prev {
  left: var(--space-md);
}

.img-modal__nav--next {
  right: var(--space-md);
}

.img-modal__position {
  position: absolute;
  z-index: 1;
  bottom: var(--space-md);
  left: 50%;
  translate: -50% 0;
  color: var(--muted);
  font-size: var(--fs-body);
}
</style>
