<script setup lang="ts">
import { computed, ref } from 'vue';
import { Avatar, Icon } from '@chalie/shared';

const props = defineProps<{ userId: number | null; modelValue: string; uploaded?: string[] }>();

const emit = defineEmits<{
  'update:modelValue': [preset: string];
  upload: [blob: Blob];
}>();

const PRESET_PATTERN = /^a\d+$/;

const PRESET_IDS: string[] = Array.from({ length: 12 }, (_, i) => `a${i}`);

const fileInput = ref<HTMLInputElement | null>(null);

const displayAvatar = computed(() => {
  if (props.userId !== null || PRESET_PATTERN.test(props.modelValue)) return props.modelValue;
  return 'a0';
});

function pickFile(): void {
  fileInput.value?.click();
}

async function onFileChange(event: Event): Promise<void> {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file) return;
  const bitmap = await createImageBitmap(file);
  const side = Math.min(bitmap.width, bitmap.height);
  const canvas = document.createElement('canvas');
  canvas.width = 256;
  canvas.height = 256;
  const ctx = canvas.getContext('2d');
  if (!ctx) {
    bitmap.close();
    return;
  }
  ctx.drawImage(bitmap, (bitmap.width - side) / 2, (bitmap.height - side) / 2, side, side, 0, 0, 256, 256);
  bitmap.close();
  canvas.toBlob((blob) => {
    if (blob) emit('upload', blob);
  }, 'image/png');
}
</script>

<template>
  <div class="avatar-picker">
    <div class="avatar-picker__current">
      <Avatar :user-id="userId ?? 0" :avatar="displayAvatar" :size="64" />
      <div class="avatar-picker__actions">
        <button class="btn" type="button" @click="pickFile">
          <Icon name="upload" :size="16" /> Upload picture
        </button>
        <p class="avatar-picker__hint">Or pick one below.</p>
      </div>
    </div>
    <div class="avatar-picker__grid">
      <button
        v-for="token in uploaded"
        :key="token"
        type="button"
        class="avatar-picker__preset"
        :class="{ 'avatar-picker__preset--selected': token === modelValue }"
        @click="emit('update:modelValue', token)"
      >
        <Avatar :user-id="userId ?? 0" :avatar="token" :size="40" />
      </button>
      <button
        v-for="id in PRESET_IDS"
        :key="id"
        type="button"
        class="avatar-picker__preset"
        :class="{ 'avatar-picker__preset--selected': id === modelValue }"
        @click="emit('update:modelValue', id)"
      >
        <Avatar :user-id="userId ?? 0" :avatar="id" :size="40" />
      </button>
    </div>
    <input ref="fileInput" type="file" accept="image/*" class="avatar-picker__file" aria-label="Upload picture" @change="onFileChange" />
  </div>
</template>

<style scoped>
.avatar-picker { display: flex; flex-direction: column; gap: var(--space-md); }
.avatar-picker__current { display: flex; align-items: center; gap: var(--space-md); }
.avatar-picker__hint { margin: var(--space-xs) 0 0; color: var(--muted); font: 400 var(--fs-body)/1.3 var(--font-ui); }
.avatar-picker__grid { display: flex; flex-wrap: wrap; gap: var(--space-sm); }
.avatar-picker__preset {
  display: inline-flex;
  padding: 2px;
  border: none;
  border-radius: 50%;
  background: none;
  cursor: pointer;
}
.avatar-picker__preset--selected { box-shadow: 0 0 0 2px var(--pink); }
.avatar-picker__file { display: none; }
</style>