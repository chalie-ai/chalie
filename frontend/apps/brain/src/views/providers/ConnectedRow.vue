<script setup lang="ts">
import { Icon } from '@chalie/shared';
import type { Provider } from '../../api/providers';
import { eyeTitle, videoTitle } from './format';
import ProviderLogo from './ProviderLogo.vue';

defineProps<{ provider: Provider; roles: string[] }>();

const emit = defineEmits<{ edit: [] }>();
</script>

<template>
  <button type="button" class="pv-row" @click="emit('edit')">
    <span class="pv-avatar pv-avatar--sm"><ProviderLogo :platform="provider.platform" /></span>
    <span class="pv-row-name">{{ provider.name }}</span>
    <span class="pv-row-model">{{ provider.model || 'no model' }}</span>
    <span class="pv-row-eye" :title="eyeTitle(provider)">
      <Icon name="eye" :size="16" :class="{ 'pv-row-eye--off': !provider.supports_vision }" />
    </span>
    <span class="pv-row-video" :title="videoTitle(provider)">
      <Icon name="play" :size="16" :class="{ 'pv-row-video--off': provider.video_limit <= 0 }" />
    </span>
    <span class="pv-row-pills">
      <span
        v-for="r in roles"
        :key="r"
        :class="['pv-pill', { 'pv-pill--main': r === 'Main' }]"
        >{{ r }}</span
      >
    </span>
    <span :class="['pv-row-status', { 'pv-row-status--warn': provider.decrypt_failed }]">
      <span class="pv-row-dot" />
      {{ provider.decrypt_failed ? 'Re-enter key' : 'Ready' }}
    </span>
    <Icon name="chevron-right" :size="16" class="pv-row-chev" />
  </button>
</template>

<style scoped>
.pv-row {
  display: grid;
  grid-template-columns: 28px minmax(0, 1fr) minmax(0, 1fr) 16px 16px 150px 104px 16px;
  grid-template-areas: 'avatar name model eye video pills status chev';
  align-items: center;
  gap: 8px;
  width: 100%;
  min-height: 48px;
  padding: 6px 12px;
  border: 0;
  border-radius: 0;
  background: transparent;
  color: var(--text);
  font: inherit;
  text-align: left;
  cursor: pointer;
}

.pv-row:hover {
  background: var(--surface-2);
}

.pv-row-name {
  grid-area: name;
  min-width: 0;
  font-weight: 500;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.pv-row-model {
  grid-area: model;
  min-width: 0;
  font-family: var(--font-mono);
  font-size: var(--fs-mono);
  color: var(--muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.pv-row-eye {
  grid-area: eye;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--muted);
}

.pv-row-eye--off {
  opacity: 0.4;
}

.pv-row-video {
  grid-area: video;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--muted);
}

.pv-row-video--off {
  opacity: 0.4;
}

.pv-row-pills {
  grid-area: pills;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 4px;
  flex-wrap: wrap;
}

.pv-row-status {
  grid-area: status;
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--muted);
  font-size: var(--fs-mono);
  white-space: nowrap;
}

.pv-row-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--allow-text);
  flex-shrink: 0;
}

.pv-row-status--warn {
  color: var(--ask-text);
}

.pv-row-status--warn .pv-row-dot {
  background: var(--ask-text);
}

.pv-row-chev {
  grid-area: chev;
  justify-self: center;
  color: var(--muted);
}

@media (max-width: 640px) {
  .pv-row {
    grid-template-columns: 28px minmax(0, 1fr) fit-content(55%) 16px;
    grid-template-areas:
      'avatar name pills chev'
      'avatar model status chev';
    row-gap: 2px;
  }

  .pv-row-pills {
    min-width: 0;
  }

  .pv-row-status {
    flex-wrap: wrap;
    min-width: 0;
    white-space: normal;
  }

  .pv-row-eye {
    display: none;
  }

  .pv-row-video {
    display: none;
  }

  .pv-row-chev {
    align-self: center;
  }
}
</style>