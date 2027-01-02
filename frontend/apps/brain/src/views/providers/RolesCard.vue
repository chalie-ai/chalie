<script setup lang="ts">
import { computed, nextTick } from 'vue';
import type { PinnedRole, Provider } from '../../api/providers';

const props = defineProps<{
  providers: Provider[];
  selectedId: number | null;
  pinned: Record<PinnedRole, number | null>;
  error: string;
}>();

const emit = defineEmits<{
  setMain: [value: string];
  pin: [role: PinnedRole, value: string];
}>();

const mainValue = computed(() => String(props.selectedId ?? ''));

const rows = computed(() => [
  pinnedRow(
    'vision',
    'Vision',
    'Looks at images. Only providers that passed the image check are listed.',
    props.providers.filter((p) => p.supports_vision),
  ),
  pinnedRow(
    'video',
    'Video',
    'Watches videos. Only providers that passed the video check are listed.',
    props.providers.filter((p) => p.video_limit > 0),
  ),
  pinnedRow('delegate', 'Delegate', 'Every subagent runs on this provider.', props.providers),
]);

function pinnedRow(role: PinnedRole, name: string, purpose: string, choices: Provider[]) {
  const chosen = choices.find((p) => p.id === props.pinned[role]);
  return { role, name, purpose, choices, value: String(chosen?.id ?? '') };
}

function onMain(event: Event): void {
  const el = event.target as HTMLSelectElement;
  emit('setMain', el.value);
  void nextTick(() => {
    el.value = mainValue.value;
  });
}

function onPin(event: Event, role: PinnedRole): void {
  const el = event.target as HTMLSelectElement;
  emit('pin', role, el.value);
  void nextTick(() => {
    el.value = rows.value.find((row) => row.role === role)?.value ?? '';
  });
}
</script>

<template>
  <h3 class="pv-roles-label">Who does what</h3>
  <div class="pv-roles-card">
    <div class="pv-role-row">
      <div class="pv-role-name">Main</div>
      <div class="pv-role-sub">Answers your chats.</div>
      <select aria-label="Main provider" :value="mainValue" @change="onMain">
        <option v-if="selectedId == null" value="" disabled>Select a provider</option>
        <option v-for="p in providers" :key="p.id" :value="p.id">{{ p.name }}</option>
      </select>
    </div>
    <div v-for="row in rows" :key="row.role" class="pv-role-row">
      <div class="pv-role-name">{{ row.name }}</div>
      <div class="pv-role-sub">{{ row.purpose }}</div>
      <select :aria-label="`${row.name} provider`" :value="row.value" @change="onPin($event, row.role)">
        <option value="">Use main provider</option>
        <option v-for="p in row.choices" :key="p.id" :value="p.id">{{ p.name }}</option>
      </select>
    </div>
  </div>
  <p v-if="error" class="pv-msg pv-msg--bad" role="alert">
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

@media (max-width: 860px) {
  .pv-role-row {
    grid-template-columns: 1fr;
    gap: 6px;
  }
}
</style>
