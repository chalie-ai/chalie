<script setup lang="ts">
import { computed } from 'vue';
import type { Provider } from '../../api/providers';

const props = defineProps<{
  providers: Provider[];
  selectedId: number | null;
  visionId: number | null;
  visionSource: string;
  delegateId: number | null;
  delegateSource: string;
  error: string;
}>();

const emit = defineEmits<{
  setMain: [value: string];
  setVision: [value: string];
  setDelegate: [value: string];
}>();

const visionCapable = computed(() => props.providers.filter((p) => p.supports_vision));

const mainSupportsVision = computed(
  () => props.selectedId != null && visionCapable.value.some((p) => p.id === props.selectedId),
);

const visionSelectValue = computed(() =>
  props.visionSource === 'explicit' && props.visionId != null ? String(props.visionId) : '',
);

const delegateSelectValue = computed(() =>
  props.delegateSource === 'explicit' && props.delegateId != null ? String(props.delegateId) : '',
);
</script>

<template>
  <h3 class="pv-roles-label">Who does what</h3>
  <div class="pv-roles-card">
    <div class="pv-role-row">
      <div class="pv-role-name">Main</div>
      <div class="pv-role-sub">Answers your chats.</div>
      <select
        aria-label="Main provider"
        :value="selectedId != null ? String(selectedId) : ''"
        @change="emit('setMain', ($event.target as HTMLSelectElement).value)"
      >
        <option v-if="selectedId == null" value="" disabled>Select a provider</option>
        <option v-for="p in providers" :key="p.id" :value="p.id">{{ p.name }}</option>
      </select>
    </div>
    <div class="pv-role-row">
      <div class="pv-role-name">Vision</div>
      <div class="pv-role-sub">Looks at images. Only providers that passed the image check are listed.</div>
      <select
        v-if="visionCapable.length > 0"
        aria-label="Vision provider"
        :value="visionSelectValue"
        @change="emit('setVision', ($event.target as HTMLSelectElement).value)"
      >
        <option v-if="mainSupportsVision" value="">Use main provider</option>
        <option v-for="p in visionCapable" :key="p.id" :value="p.id">{{ p.name }}</option>
      </select>
      <select v-else aria-label="Vision provider" disabled>
        <option value="">Disabled — no vision-capable providers</option>
      </select>
    </div>
    <div class="pv-role-row">
      <div class="pv-role-name">Delegate</div>
      <div class="pv-role-sub">Every subagent runs on this provider.</div>
      <select
        aria-label="Delegate provider"
        :value="delegateSelectValue"
        @change="emit('setDelegate', ($event.target as HTMLSelectElement).value)"
      >
        <option value="">Use main provider</option>
        <option v-for="p in providers" :key="p.id" :value="p.id">{{ p.name }}</option>
      </select>
    </div>
  </div>
  <p v-if="error" class="pv-roles-error" role="alert">
    {{ error }}
  </p>
</template>

<style scoped>
.pv-roles-label {
  margin: 24px 0 8px;
  font-size: var(--fs-mono);
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--muted);
}

.pv-roles-card {
  border-radius: var(--radius-card);
  background: var(--surface);
  overflow: hidden;
}

.pv-role-row {
  display: grid;
  grid-template-columns: 140px minmax(0, 1fr) minmax(0, 260px);
  align-items: center;
  gap: 12px;
  padding: 10px 12px;
}

.pv-role-row + .pv-role-row {
  box-shadow: inset 0 1px 0 var(--line);
}

.pv-role-name {
  font-weight: 600;
}

.pv-role-sub {
  color: var(--muted);
  font-size: var(--fs-body);
}

.pv-roles-error {
  margin: 8px 0 0;
  color: var(--deny-text);
  font-size: var(--fs-body);
}

@media (max-width: 860px) {
  .pv-role-row {
    grid-template-columns: 1fr;
    gap: 6px;
  }
}
</style>