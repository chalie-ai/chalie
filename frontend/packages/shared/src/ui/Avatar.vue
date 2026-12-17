<script setup lang="ts">
import { computed } from 'vue';
import { getHost } from '../config/host';
import { currentAccessToken } from '../services/authTokens';
import { AVATAR_PRESETS, avatarSvg } from './avatarPresets';

const props = withDefaults(defineProps<{ userId: number; avatar: string; size?: number }>(), { size: 32 });

const PRESET_PATTERN = /^a(\d+)$/;

const presetIndex = computed(() => {
  const match = PRESET_PATTERN.exec(props.avatar);
  if (!match) return null;
  const index = Number(match[1]);
  return index < AVATAR_PRESETS.length ? index : null;
});

const uploadSrc = computed(() => {
  const token = currentAccessToken() ?? '';
  const host = getHost().replace(/\/$/, '');
  return `${host}/api/avatars/${props.userId}?access_token=${encodeURIComponent(token)}&v=${props.avatar}`;
});
</script>

<template>
  <!-- eslint-disable-next-line vue/no-v-html -->
  <span v-if="presetIndex !== null" class="avatar avatar--preset" role="img" aria-label="Avatar" :style="{ width: `${size}px`, height: `${size}px` }" v-html="avatarSvg(presetIndex)" />
  <img
    v-else
    class="avatar avatar--upload"
    :src="uploadSrc"
    :width="size"
    :height="size"
    alt="Avatar"
  />
</template>

<style scoped>
.avatar { display: block; flex: none; border-radius: 50%; overflow: hidden; }
.avatar :deep(svg) { display: block; width: 100%; height: 100%; }
.avatar--upload { object-fit: cover; }
</style>