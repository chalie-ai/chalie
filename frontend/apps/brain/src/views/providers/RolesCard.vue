<script setup lang="ts">
import { computed, nextTick } from 'vue';
import type { Provider } from '../../api/providers';

const props = defineProps<{
  providers: Provider[];
  selectedId: number | null;
  visionId: number | null;
  visionSource: string;
  videoId: number | null;
  videoSource: string;
  delegateId: number | null;
  delegateSource: string;
  error: string;
}>();

const emit = defineEmits<{
  setMain: [value: string];
  setVision: [value: string];
  setVideo: [value: string];
  setDelegate: [value: string];
}>();

const visionCapable = computed(() => props.providers.filter((p) => p.supports_vision));

const visionSelectValue = computed(() => {
  if (props.visionSource === 'explicit' && props.visionId != null) {
    const p = props.providers.find((x) => x.id === props.visionId);
    if (p?.supports_vision) return String(p.id);
  }
  return '';
});

const videoCapable = computed(() => props.providers.filter((p) => p.video_limit > 0));

const videoSelectValue = computed(() => {
  if (props.videoSource === 'explicit' && props.videoId != null) {
    const p = props.providers.find((x) => x.id === props.videoId);
    if (p && p.video_limit > 0) return String(p.id);
  }
  return '';
});

const delegateSelectValue = computed(() =>
  props.delegateSource === 'explicit' && props.delegateId != null ? String(props.delegateId) : '',
);

const mainSelectValue = computed(() =>
  props.selectedId != null ? String(props.selectedId) : '',
);

const roleSelectValues: Record<'main' | 'vision' | 'video' | 'delegate', () => string> = {
  main: () => mainSelectValue.value,
  vision: () => visionSelectValue.value,
  video: () => videoSelectValue.value,
  delegate: () => delegateSelectValue.value,
};

function onRoleChange(event: Event, kind: 'main' | 'vision' | 'video' | 'delegate'): void {
  const el = event.target as HTMLSelectElement;
  if (kind === 'main') emit('setMain', el.value);
  else if (kind === 'vision') emit('setVision', el.value);
  else if (kind === 'video') emit('setVideo', el.value);
  else emit('setDelegate', el.value);
  void nextTick(() => {
    el.value = roleSelectValues[kind]();
  });
}
</script>

<template>
  <h3 class="pv-roles-label">Who does what</h3>
  <div class="pv-roles-card">
    <div class="pv-role-row">
      <div class="pv-role-name">Main</div>
      <div class="pv-role-sub">Answers your chats.</div>
      <select
        aria-label="Main provider"
        :value="mainSelectValue"
        @change="onRoleChange($event, 'main')"
      >
        <option v-if="selectedId == null" value="" disabled>Select a provider</option>
        <option v-for="p in providers" :key="p.id" :value="p.id">{{ p.name }}</option>
      </select>
    </div>
    <div class="pv-role-row">
      <div class="pv-role-name">Vision</div>
      <div class="pv-role-sub">Looks at images. Only providers that passed the image check are listed.</div>
      <select
        aria-label="Vision provider"
        :value="visionSelectValue"
        @change="onRoleChange($event, 'vision')"
      >
        <option value="">Use main provider</option>
        <option v-for="p in visionCapable" :key="p.id" :value="p.id">{{ p.name }}</option>
      </select>
    </div>
    <div class="pv-role-row">
      <div class="pv-role-name">Video</div>
      <div class="pv-role-sub">Watches videos. Only providers that passed the video check are listed.</div>
      <select
        aria-label="Video provider"
        :value="videoSelectValue"
        @change="onRoleChange($event, 'video')"
      >
        <option value="">Use main provider</option>
        <option v-for="p in videoCapable" :key="p.id" :value="p.id">{{ p.name }}</option>
      </select>
    </div>
    <div class="pv-role-row">
      <div class="pv-role-name">Delegate</div>
      <div class="pv-role-sub">Every subagent runs on this provider.</div>
      <select
        aria-label="Delegate provider"
        :value="delegateSelectValue"
        @change="onRoleChange($event, 'delegate')"
      >
        <option value="">Use main provider</option>
        <option v-for="p in providers" :key="p.id" :value="p.id">{{ p.name }}</option>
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