<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';

interface Image {
  src: string;
  alt?: string;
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

const fitStyle = computed(() =>
  props.fill && ratio.value
    ? { width: `min(${props.maxW}, calc(${props.maxH} * ${ratio.value}))` }
    : { maxWidth: props.maxW, maxHeight: props.maxH },
);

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
    if (total.value < 2) return;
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
      <img
        class="img-modal__img"
        :key="current"
        :src="images[current].src"
        :alt="images[current].alt"
        :style="fitStyle"
        referrerpolicy="no-referrer"
        @load="onLoad"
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
}

.img-modal__close {
  position: absolute;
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
  bottom: var(--space-md);
  left: 50%;
  translate: -50% 0;
  color: var(--muted);
  font-size: var(--fs-body);
}
</style>
