<script setup lang="ts">
import { Icon, LoadingSkeleton } from '@chalie/shared';
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import type { CatalogEntry, CatalogRegion, Provider } from '../api/providers';
import { providers } from '../api/providers';
import { system } from '../api';
import { apiErrorMessage } from '../api/http';
import { useShellStore } from '../stores/shell';
import ConnectedRow from './providers/ConnectedRow.vue';
import RolesCard from './providers/RolesCard.vue';
import ProviderPicker from './providers/ProviderPicker.vue';
import ProviderForm from './providers/ProviderForm.vue';

const shell = useShellStore();

const providerList = ref<Provider[]>([]);
const loading = ref(true);
const loadError = ref('');

const selectedId = ref<number | null>(null);
const visionId = ref<number | null>(null);
const visionSource = ref('none');
const videoId = ref<number | null>(null);
const videoSource = ref('none');
const delegateId = ref<number | null>(null);
const delegateSource = ref('none');
const roleError = ref('');

const catalog = ref<CatalogEntry[]>([]);
const catalogLoaded = ref(false);
const catalogError = ref('');

const mode = ref<'list' | 'connect' | 'edit'>('list');
const picked = ref<CatalogEntry | null>(null);
const preset = computed<CatalogEntry | null>(() => {
  if (mode.value === 'connect') return picked.value;
  if (mode.value === 'edit') {
    const p = editing.value;
    return p ? presetFor(p) : null;
  }
  return null;
});
const presetRegion = ref<CatalogRegion | null>(null);
const editing = ref<Provider | null>(null);

const narrow = ref(false);
const narrowQuery = window.matchMedia('(max-width: 860px)');
function syncNarrow(): void {
  narrow.value = narrowQuery.matches;
}

onMounted(() => {
  syncNarrow();
  narrowQuery.addEventListener('change', syncNarrow);
  void load();
});

onBeforeUnmount(() => {
  narrowQuery.removeEventListener('change', syncNarrow);
});

const backToPicker = computed(() => narrow.value && picked.value != null);
function onBack(): void {
  if (backToPicker.value) {
    clearPick();
    return;
  }
  backToList();
}

async function load(): Promise<void> {
  loadError.value = '';
  try {
    const [provRes, selRes, visRes, vidRes, delRes] = await Promise.all([
      providers.list(),
      providers.getSelected(),
      providers.getVision(),
      providers.getVideo(),
      providers.getDelegate(),
    ]);
    providerList.value = provRes;
    selectedId.value = selRes.provider ? selRes.provider.id : null;
    visionId.value = visRes.provider ? visRes.provider.id : null;
    visionSource.value = visRes.source || 'none';
    videoId.value = vidRes.provider ? vidRes.provider.id : null;
    videoSource.value = vidRes.source || 'none';
    delegateId.value = delRes.provider ? delRes.provider.id : null;
    delegateSource.value = delRes.source || 'none';
  } catch (e: unknown) {
    loadError.value = apiErrorMessage(e, 'Failed to connect to backend');
  } finally {
    loading.value = false;
  }
}

async function ensureCatalog(): Promise<void> {
  if (catalogLoaded.value) return;
  catalogError.value = '';
  try {
    const res = await providers.getCatalog();
    catalog.value = Array.isArray(res) ? res : [];
    catalogLoaded.value = true;
  } catch (e: unknown) {
    catalog.value = [];
    catalogError.value = apiErrorMessage(e, 'Could not load provider catalog');
  }
}

function roleLabels(id: number): string[] {
  const labels: string[] = [];
  if (id === selectedId.value) labels.push('Main');
  if (visionSource.value === 'explicit' && id === visionId.value) labels.push('Vision');
  if (videoSource.value === 'explicit' && id === videoId.value) labels.push('Video');
  if (delegateSource.value === 'explicit' && id === delegateId.value) labels.push('Delegate');
  return labels;
}

async function onSetMain(value: string): Promise<void> {
  roleError.value = '';
  try {
    const res = await providers.setSelected(Number(value));
    selectedId.value = res.provider ? res.provider.id : null;
  } catch (e: unknown) {
    roleError.value = apiErrorMessage(e, 'Failed to set main provider');
  }
}

async function onSetVision(value: string): Promise<void> {
  const pid = value === '' ? null : Number(value);
  roleError.value = '';
  try {
    const res = await providers.setVision(pid);
    visionId.value = res.provider ? res.provider.id : null;
    visionSource.value = res.source || (pid == null ? 'auto' : 'explicit');
  } catch (e: unknown) {
    roleError.value = apiErrorMessage(e, 'Failed to set vision provider');
  }
}

async function onSetVideo(value: string): Promise<void> {
  const pid = value === '' ? null : Number(value);
  roleError.value = '';
  try {
    const res = await providers.setVideo(pid);
    videoId.value = res.provider ? res.provider.id : null;
    videoSource.value = res.source || (pid == null ? 'auto' : 'explicit');
  } catch (e: unknown) {
    roleError.value = apiErrorMessage(e, 'Failed to set video provider');
  }
}

async function onSetDelegate(value: string): Promise<void> {
  const pid = value === '' ? null : Number(value);
  roleError.value = '';
  try {
    const res = await providers.setDelegate(pid);
    delegateId.value = res.provider ? res.provider.id : null;
    delegateSource.value = res.source || (pid == null ? 'auto' : 'explicit');
  } catch (e: unknown) {
    roleError.value = apiErrorMessage(e, 'Failed to set delegate provider');
  }
}

async function startConnect(): Promise<void> {
  picked.value = null;
  presetRegion.value = null;
  editing.value = null;
  mode.value = 'connect';
  await ensureCatalog();
}

function onPick(entry: CatalogEntry, region: CatalogRegion | null): void {
  picked.value = { ...entry };
  presetRegion.value = region;
}

function clearPick(): void {
  picked.value = null;
  presetRegion.value = null;
}

function presetFor(provider: Provider): CatalogEntry {
  const match = catalog.value.find((c) => c.platform === provider.platform);
  if (match) return match;
  return {
    id: 'edit',
    name: provider.name,
    platform: provider.platform,
    group: 'other',
    description: '',
    aliases: [],
    host: provider.host || '',
    needs_key: false,
    needs_host: !!provider.host,
    regions: [],
  };
}

async function openEdit(id: number): Promise<void> {
  await ensureCatalog();
  const p = providerList.value.find((x) => x.id === id);
  if (!p) return;
  editing.value = p;
  presetRegion.value = null;
  mode.value = 'edit';
}

async function onSaved(): Promise<void> {
  await load();
  backToList();
  if (shell.providersOnly) {
    try {
      const sd = await system.authStatus();
      if (sd.has_providers) shell.liftProvidersOnly();
    } catch {}
  }
}

async function onDeleted(): Promise<void> {
  await load();
  backToList();
}

function backToList(): void {
  mode.value = 'list';
  picked.value = null;
  presetRegion.value = null;
  editing.value = null;
}
</script>

<template>
  <div v-if="mode === 'list'" class="pv-page">
    <div class="panel-header">
      <h2>Providers</h2>
      <button type="button" class="btn btn-primary" @click="startConnect">
        <Icon name="plus" :size="16" />
        Connect a provider
      </button>
    </div>

    <p v-if="loadError" class="pv-load-error" role="alert">
      <Icon name="triangle-alert" :size="16" />
      {{ loadError }}
    </p>

    <LoadingSkeleton v-if="loading" class="pv-skeleton" :rows="4" label="Loading providers" />

    <div v-else-if="providerList.length === 0" class="empty-state">
      <h3>No providers</h3>
      <p>Add your first LLM provider to get started.</p>
      <button type="button" class="btn btn-primary pv-empty-btn" @click="startConnect">
        <Icon name="plus" :size="16" />
        Connect a provider
      </button>
    </div>

    <template v-else>
      <div class="pv-card">
        <ConnectedRow
          v-for="p in providerList"
          :key="p.id"
          :provider="p"
          :roles="roleLabels(p.id)"
          @edit="openEdit(p.id)"
        />
      </div>
      <RolesCard
        :providers="providerList"
        :selected-id="selectedId"
        :vision-id="visionId"
        :vision-source="visionSource"
        :video-id="videoId"
        :video-source="videoSource"
        :delegate-id="delegateId"
        :delegate-source="delegateSource"
        :error="roleError"
        @set-main="onSetMain"
        @set-vision="onSetVision"
        @set-video="onSetVideo"
        @set-delegate="onSetDelegate"
      />
    </template>
  </div>

  <div v-else-if="mode === 'connect'" class="pv-page">
    <div class="panel-header">
      <button type="button" class="btn pv-back" @click="onBack">
        <Icon name="chevron-left" :size="16" />
        {{ backToPicker ? 'Providers list' : 'Providers' }}
      </button>
      <h2>Connect a provider</h2>
    </div>

    <p v-if="catalogError" class="pv-load-error" role="alert">
      <Icon name="triangle-alert" :size="16" />
      {{ catalogError }}
      <button type="button" class="btn btn-sm" @click="ensureCatalog">Try again</button>
    </p>

    <div :class="['pv-connect', { 'has-pick': preset != null }]">
      <div class="pv-picker-side">
        <ProviderPicker :catalog="catalog" :selected-id="preset?.id ?? null" @pick="onPick" />
      </div>
      <div class="pv-form-side">
        <ProviderForm
          v-if="preset"
          :key="`connect-${preset.id}-${presetRegion?.label ?? ''}`"
          :preset="preset"
          :initial-region="presetRegion"
          :editing="null"
          :held-roles="[]"
          @saved="onSaved"
        />
        <div v-else class="pv-hint-card">
          <span class="pv-hint-tile">
            <Icon name="layout-grid" :size="24" />
          </span>
          <h3>Pick a provider</h3>
          <p>Choose one from the list. Chalie fills in the connection details and fetches its models.</p>
        </div>
      </div>
    </div>
  </div>

  <div v-else class="pv-page">
    <div class="panel-header">
      <button type="button" class="btn pv-back" @click="backToList">
        <Icon name="chevron-left" :size="16" />
        Providers
      </button>
      <h2>Edit provider</h2>
    </div>
    <p v-if="catalogError" class="pv-load-error" role="alert">
      <Icon name="triangle-alert" :size="16" />
      {{ catalogError }}
      <button type="button" class="btn btn-sm" @click="ensureCatalog">Try again</button>
    </p>
    <ProviderForm
      v-if="editing && preset"
      :key="`edit-${editing.id}-${catalogLoaded ? 'catalog' : 'unknown'}`"
      :preset="preset"
      :initial-region="presetRegion"
      :editing="editing"
      :held-roles="roleLabels(editing.id)"
      @saved="onSaved"
      @deleted="onDeleted"
    />
  </div>
</template>

<style scoped>
.panel-header h2 {
  font-weight: 700;
}

.pv-load-error {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0 0 12px;
  color: var(--deny-text);
  font-size: var(--fs-body);
}

.pv-skeleton {
  max-width: 640px;
}

.pv-card {
  border-radius: var(--radius-card);
  background: var(--surface);
  overflow: hidden;
}

.pv-card > *:not(:first-child) {
  box-shadow: inset 0 1px 0 var(--line);
}

.pv-empty-btn {
  margin-top: 16px;
}

.pv-back {
  background: transparent;
  color: var(--muted);
}

.pv-back:hover:not(:disabled) {
  background: var(--cell);
  color: var(--text);
}

.pv-connect {
  display: grid;
  grid-template-columns: minmax(340px, 400px) minmax(0, 1fr);
  gap: 16px;
  align-items: start;
}

.pv-hint-card {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 10px;
  padding: 24px;
  border-radius: var(--radius-card);
  background: var(--surface);
  color: var(--muted);
}

.pv-hint-card h3 {
  margin: 0;
  font-size: var(--fs-body);
  font-weight: 700;
  color: var(--text);
}

.pv-hint-card p {
  margin: 0;
  font-size: var(--fs-body);
  line-height: 1.5;
}

.pv-hint-tile {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 48px;
  height: 48px;
  border-radius: var(--radius-card);
  background: var(--cell);
  color: var(--muted);
}

@media (max-width: 860px) {
  .pv-connect {
    grid-template-columns: minmax(0, 1fr);
  }

  .pv-connect.has-pick .pv-picker-side {
    display: none;
  }

  .pv-connect:not(.has-pick) .pv-form-side {
    display: none;
  }
}
</style>