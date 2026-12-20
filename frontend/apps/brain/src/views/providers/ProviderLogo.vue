<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed } from 'vue';

const props = defineProps<{ platform: string; size?: number }>();

const logos = import.meta.glob<string>('../../assets/provider-logos/*.svg', {
  query: '?url&no-inline',
  import: 'default',
  eager: true,
});

const logosByPlatform = new Map<string, string>(
  Object.entries(logos).map(([path, url]) => {
    const file = path.slice(path.lastIndexOf('/') + 1);
    return [file.slice(0, -'.svg'.length), url];
  }),
);

const logoUrl = computed(() => logosByPlatform.get(props.platform) ?? null);
const boxSize = computed(() => `${props.size ?? 16}px`);
</script>

<template>
  <span
    v-if="logoUrl"
    class="pv-logo"
    aria-hidden="true"
    :style="{ width: boxSize, height: boxSize, '--pv-logo-mask': `url(${logoUrl})` }"
  />
  <Icon v-else name="server" :size="props.size ?? 16" />
</template>

<style scoped>
.pv-logo {
  display: block;
  flex-shrink: 0;
  background-color: currentColor;
  -webkit-mask-image: var(--pv-logo-mask);
  mask-image: var(--pv-logo-mask);
  -webkit-mask-size: contain;
  mask-size: contain;
  -webkit-mask-repeat: no-repeat;
  mask-repeat: no-repeat;
  -webkit-mask-position: center;
  mask-position: center;
}
</style>