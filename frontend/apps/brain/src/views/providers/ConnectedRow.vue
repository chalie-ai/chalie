<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed } from 'vue';
import type { Provider } from '../../api/providers';

const props = defineProps<{ provider: Provider; roles: string[] }>();

const emit = defineEmits<{ edit: [] }>();

const avatar = computed(() => {
  const s = (props.provider.name || '').trim();
  return s ? s[0].toUpperCase() : '?';
});

const eyeTitle = computed(() =>
  props.provider.supports_vision && props.provider.image_limit > 0
    ? `Sees images (${props.provider.image_limit} per request)`
    : props.provider.supports_vision
      ? 'Sees images'
      : 'Can’t see images',
);

function pillLabel(role: string): string {
  return role.charAt(0).toUpperCase() + role.slice(1);
}
</script>

<template>
  <button type="button" class="pv-row" @click="emit('edit')">
    <span class="pv-row-avatar">{{ avatar }}</span>
    <span class="pv-row-name">{{ provider.name }}</span>
    <span class="pv-row-model">{{ provider.model || 'no model' }}</span>
    <span class="pv-row-eye" :title="eyeTitle">
      <Icon name="eye" :size="16" :class="{ 'pv-row-eye--off': !provider.supports_vision }" />
    </span>
    <span class="pv-row-pills">
      <span
        v-for="r in roles"
        :key="r"
        :class="['pv-pill', { 'pv-pill--main': r === 'main' }]"
        >{{ pillLabel(r) }}</span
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
  grid-template-columns: 28px minmax(0, 1fr) minmax(0, 1fr) 16px 150px 104px 16px;
  grid-template-areas: 'avatar name model eye pills status chev';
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

.pv-row-avatar {
  grid-area: avatar;
  display: flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border-radius: var(--radius);
  background: var(--cell);
  color: var(--muted);
  font-size: var(--fs-body);
  font-weight: 700;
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

.pv-row-pills {
  grid-area: pills;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 4px;
  flex-wrap: wrap;
}

.pv-pill {
  display: inline-flex;
  align-items: center;
  height: 20px;
  padding: 0 8px;
  border-radius: 10px;
  background: var(--cell);
  color: var(--text);
  font-size: var(--fs-mono);
  font-weight: 600;
  white-space: nowrap;
}

.pv-pill--main {
  background: var(--pink);
  color: var(--on-pink);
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
    grid-template-columns: 28px minmax(0, 1fr) auto 16px;
    grid-template-areas:
      'avatar name pills chev'
      'avatar model status chev';
    row-gap: 2px;
  }

  .pv-row-eye {
    display: none;
  }

  .pv-row-avatar,
  .pv-row-chev {
    align-self: center;
  }
}
</style>