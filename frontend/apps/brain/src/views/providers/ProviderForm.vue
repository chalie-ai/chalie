<script setup lang="ts">
import { HttpError, Icon } from '@chalie/shared';
import { computed, onMounted, onUnmounted, ref, watch } from 'vue';
import type {
  CatalogEntry,
  CatalogRegion,
  ModelInfo,
  Provider,
  ProviderInput,
  TestInput,
} from '../../api/providers';
import { providers } from '../../api/providers';
import { apiErrorMessage } from '../../api/http';

const props = defineProps<{
  preset: CatalogEntry;
  initialRegion: CatalogRegion | null;
  editing: Provider | null;
  heldRoles: string[];
}>();

const emit = defineEmits<{ saved: []; deleted: []; cancel: [] }>();

const MODEL_FETCH_DEBOUNCE_MS = 600;
const DEFAULT_WINDOW_CAP = 256000;
const WINDOW_FLOOR = 8000;
const WINDOW_STEP = 1000;

const AUTH_ERROR_RE =
  /(401|403)|unauthoriz|forbidden|invalid.{0,24}(key|token|credential)|incorrect.{0,24}(key|token)|expired|revoked|authentication|api[ _-]?key/i;

const isEdit = computed(() => props.editing != null);

const needsHost = computed(() => !!props.preset.needs_host);
const needsKey = computed(() => !!props.preset.needs_key);
const hasRegions = computed(() => props.preset.regions.length > 0);

const formName = ref(props.editing?.name ?? props.preset.name);
const formHost = ref(
  props.editing?.host ?? props.initialRegion?.host ?? props.preset.host ?? '',
);
const formKey = ref('');
const formModel = ref(props.editing?.model ?? '');
const formContextWindow = ref<number | null>(props.editing?.context_window ?? null);

const regionValue = ref(
  props.initialRegion?.label ??
    props.preset.regions.find((r) => r.host === (props.editing?.host ?? ''))?.label ??
    '',
);

const keyRevealed = ref(!isEdit.value);
const revealingKey = ref(false);
const keyRevealError = ref('');
const keyError = ref(false);

const models = ref<ModelInfo[]>(
  props.editing?.model ? [{ id: props.editing.model, display_name: null }] : [],
);
const modelsFetchInFlight = ref(false);
const modelState = ref<'idle' | 'loading' | 'ok' | 'error'>('idle');
const modelError = ref('');
let modelFetchTimer: ReturnType<typeof setTimeout> | null = null;

const testing = ref(false);
const testOutcome = ref<{ ok: boolean; message: string } | null>(null);
const saving = ref(false);
const saveError = ref('');

const deleting = ref(false);
const deleteAsked = ref(false);
const deleteError = ref('');

const hostReady = computed(
  () => !needsHost.value || hasRegions.value || formHost.value.trim() !== '',
);
const keyReady = computed(
  () => !needsKey.value || formKey.value.trim() !== '' || isEdit.value,
);
const canFetch = computed(() => hostReady.value && keyReady.value);
const saveDisabled = computed(() => !formModel.value);
const canDelete = computed(() => props.heldRoles.length === 0);

const selectedModelInfo = computed(() =>
  models.value.find((m) => m.id === formModel.value) ?? null,
);

const contextMax = computed<number | null>(() => {
  if (selectedModelInfo.value?.context_window != null) return selectedModelInfo.value.context_window;
  if (isEdit.value && props.editing?.context_window != null) return props.editing.context_window;
  return null;
});

const sliderValue = computed(() => {
  if (formContextWindow.value != null) return formContextWindow.value;
  if (contextMax.value != null) return Math.min(contextMax.value, DEFAULT_WINDOW_CAP);
  return WINDOW_FLOOR;
});

const sliderMin = computed(() =>
  contextMax.value != null && contextMax.value < WINDOW_FLOOR
    ? Math.max(1, contextMax.value)
    : WINDOW_FLOOR,
);

const avatarLetter = computed(() => {
  const s = (props.editing?.name ?? props.preset.name ?? '').trim();
  return s ? s[0].toUpperCase() : '?';
});

const eyeTitle = computed(() => {
  const p = props.editing;
  if (!p) return '';
  if (p.supports_vision && p.image_limit > 0) {
    return `Sees images (${p.image_limit} per request)`;
  }
  return p.supports_vision ? 'Sees images' : 'Can’t see images';
});

function formatTokens(n: number): string {
  if (n >= 1000000) {
    const m = n / 1000000;
    return `${Number.isInteger(m) ? m : m.toFixed(1)}M`;
  }
  if (n >= 1000) return `${Math.round(n / 1000)}K`;
  return String(n);
}

function isAuthError(e: unknown, message: string): boolean {
  if (e instanceof HttpError && (e.status === 401 || e.status === 403)) return true;
  return AUTH_ERROR_RE.test(message);
}

onMounted(() => {
  void fetchModels();
});

onUnmounted(() => {
  if (modelFetchTimer !== null) {
    clearTimeout(modelFetchTimer);
    modelFetchTimer = null;
  }
});

watch(formKey, () => {
  keyError.value = false;
  if (modelFetchTimer !== null) clearTimeout(modelFetchTimer);
  modelFetchTimer = setTimeout(() => {
    void fetchModels();
  }, MODEL_FETCH_DEBOUNCE_MS);
});

watch(formModel, () => {
  const info = models.value.find((m) => m.id === formModel.value);
  if (info?.context_window != null) {
    formContextWindow.value = Math.min(info.context_window, DEFAULT_WINDOW_CAP);
  } else if (!isEdit.value) {
    formContextWindow.value = null;
  }
});

function onRegionChange(event: Event): void {
  const label = (event.target as HTMLSelectElement).value;
  const region = props.preset.regions.find((r) => r.label === label);
  if (region) formHost.value = region.host;
}

async function revealApiKey(): Promise<void> {
  const id = props.editing?.id;
  if (id == null || revealingKey.value) return;
  revealingKey.value = true;
  keyRevealError.value = '';
  try {
    formKey.value = await providers.getApiKey(id);
    keyRevealed.value = true;
  } catch (e: unknown) {
    keyRevealError.value = apiErrorMessage(e, 'Could not load the API key');
  } finally {
    revealingKey.value = false;
  }
}

async function fetchModels(): Promise<void> {
  if (modelsFetchInFlight.value || !canFetch.value) return;
  if (modelFetchTimer !== null) {
    clearTimeout(modelFetchTimer);
    modelFetchTimer = null;
  }

  const creds: { host?: string; api_key?: string; provider_id?: number } = {};
  if (needsHost.value) creds.host = formHost.value.trim();
  if (needsKey.value && formKey.value.trim()) creds.api_key = formKey.value.trim();
  if (props.editing) creds.provider_id = props.editing.id;

  modelsFetchInFlight.value = true;
  modelState.value = 'loading';
  modelError.value = '';

  try {
    const data = await providers.listModels({ platform: props.preset.platform, ...creds });
    const fetched = (data.models ?? []).filter((m) => m && m.id);
    models.value = fetched;

    const editModel = props.editing?.model ?? '';
    if (editModel && !models.value.some((m) => m.id === editModel)) {
      models.value = [...models.value, { id: editModel, display_name: null }];
    }
    if (editModel && models.value.some((m) => m.id === editModel)) {
      formModel.value = editModel;
    } else if (formModel.value && !models.value.some((m) => m.id === formModel.value)) {
      formModel.value = '';
    }

    if (data.error) {
      modelError.value = data.error;
      modelState.value = 'error';
      if (isAuthError(null, data.error)) keyError.value = true;
    } else {
      modelState.value = 'ok';
    }
  } catch (e: unknown) {
    const msg = apiErrorMessage(e, 'Failed to fetch models');
    modelError.value = msg;
    modelState.value = 'error';
    if (isAuthError(e, msg)) keyError.value = true;
  } finally {
    modelsFetchInFlight.value = false;
  }
}

function onCtxInput(event: Event): void {
  const el = event.target as HTMLInputElement;
  let v = Number(el.value);
  const max = contextMax.value;
  if (max != null && max - v < WINDOW_STEP) v = max;
  formContextWindow.value = v;
}

async function testConnection(): Promise<void> {
  if (testing.value) return;
  testing.value = true;
  testOutcome.value = null;

  const body: TestInput = {
    platform: props.preset.platform,
    model: formModel.value,
  };
  if (needsHost.value) body.host = formHost.value.trim();
  if (needsKey.value && formKey.value.trim()) body.api_key = formKey.value.trim();
  if (props.editing) body.provider_id = props.editing.id;

  try {
    const res = await providers.test(body);
    testOutcome.value = res.success
      ? { ok: true, message: 'Connected. The model answered.' }
      : { ok: false, message: res.error || res.message || 'Test failed' };
  } catch (e: unknown) {
    testOutcome.value = { ok: false, message: apiErrorMessage(e, 'Test failed') };
  }
  testing.value = false;
}

async function save(): Promise<void> {
  if (saving.value || !formModel.value) return;
  saving.value = true;
  saveError.value = '';

  const body: ProviderInput = {
    platform: props.preset.platform,
    name: formName.value.trim(),
    model: formModel.value,
    context_window: formContextWindow.value || null,
  };
  if (needsHost.value) body.host = formHost.value.trim();
  if (needsKey.value && keyRevealed.value) {
    const k = formKey.value.trim();
    if (k) body.api_key = k;
  }

  const id = props.editing?.id ?? null;
  try {
    if (id != null) {
      await providers.update(id, body);
    } else {
      await providers.create(body);
    }
    emit('saved');
  } catch (e: unknown) {
    saveError.value = apiErrorMessage(e, 'Save failed');
  } finally {
    saving.value = false;
  }
}

async function doDelete(): Promise<void> {
  const id = props.editing?.id;
  if (id == null || deleting.value) return;
  deleting.value = true;
  deleteError.value = '';
  try {
    await providers.delete(id);
    emit('deleted');
  } catch (e: unknown) {
    deleteError.value = apiErrorMessage(e, 'Delete failed');
  } finally {
    deleting.value = false;
  }
}
</script>

<template>
  <form class="pv-form" autocomplete="off" @submit.prevent="save">
    <div class="pv-form-title">
      <span class="pv-form-avatar">{{ avatarLetter }}</span>
      <div>
        <h3>{{ isEdit ? editing?.name : `Connect ${preset.name}` }}</h3>
        <p class="pv-form-sub">
          {{ isEdit ? 'Edit this provider' : preset.description || preset.name }}
        </p>
      </div>
    </div>

    <div v-if="isEdit && editing" class="pv-edit-info">
      <span class="pv-edit-pills">
        <span
          v-for="r in heldRoles"
          :key="r"
          :class="['pv-pill', { 'pv-pill--main': r === 'Main' }]"
          >{{ r }}</span
        >
      </span>
      <span class="pv-edit-vision" :title="eyeTitle">
        <Icon name="eye" :size="16" :class="{ 'pv-edit-vision--off': !editing.supports_vision }" />
        {{ editing.supports_vision ? eyeTitle : 'Can’t see images' }}
      </span>
      <span v-if="editing.decrypt_failed" class="pv-edit-warn">
        <Icon name="triangle-alert" :size="16" />
        Key can’t be read. Enter it again.
      </span>
    </div>

    <div class="pv-field">
      <label for="pvName">Name</label>
      <input id="pvName" v-model="formName" type="text" required />
    </div>

    <div v-if="hasRegions" class="pv-field">
      <label for="pvRegion">Region or plan</label>
      <select id="pvRegion" :value="regionValue" @change="onRegionChange">
        <option value="" disabled>Select a region…</option>
        <option v-for="r in preset.regions" :key="r.label" :value="r.label">{{ r.label }}</option>
      </select>
      <p class="pv-help">Chalie fills in the right address for this choice.</p>
    </div>

    <div v-if="needsHost && !hasRegions" class="pv-field">
      <label for="pvHost">Host address</label>
      <input
        id="pvHost"
        v-model="formHost"
        type="text"
        placeholder="https://…"
        class="pv-mono-input"
        @blur="fetchModels"
      />
    </div>

    <div v-if="needsKey" class="pv-field">
      <label for="pvKey">API key</label>
      <template v-if="isEdit && !keyRevealed">
        <button type="button" class="btn" :disabled="revealingKey" @click="revealApiKey">
          {{ revealingKey ? 'Loading…' : 'Change API key' }}
        </button>
        <p class="pv-help">Saved. Hidden until you change it.</p>
        <p v-if="keyRevealError" class="pv-msg pv-msg--bad" role="alert">
          <Icon name="triangle-alert" :size="16" />
          {{ keyRevealError }}
        </p>
      </template>
      <template v-else>
        <input
          id="pvKey"
          v-model="formKey"
          :type="isEdit ? 'text' : 'password'"
          :autocomplete="isEdit ? 'off' : 'new-password'"
          spellcheck="false"
          :class="{ 'pv-input--err': keyError }"
          :placeholder="isEdit ? 'Leave blank to keep the saved key' : 'Paste your API key'"
        />
        <p v-if="keyError" class="pv-msg pv-msg--bad" role="alert">
          <Icon name="triangle-alert" :size="16" />
          {{ preset.name }} did not accept this key. Check it was copied in full, with no spaces.
        </p>
      </template>
    </div>

    <div class="pv-field">
      <div class="pv-label-row">
        <label for="pvModel">Model</label>
        <button
          type="button"
          class="pv-refresh-btn"
          title="Refresh model list"
          aria-label="Refresh model list"
          :disabled="modelsFetchInFlight"
          @click="fetchModels"
        >
          <Icon name="refresh-cw" :size="14" :class="{ spinning: modelsFetchInFlight }" />
        </button>
      </div>
      <select
        id="pvModel"
        v-model="formModel"
        class="pv-model-select"
        :disabled="!canFetch"
      >
        <option v-if="!canFetch" value="">Add a working key to see models</option>
        <template v-else>
          <option value="">Select a model…</option>
          <option v-for="m in models" :key="m.id" :value="m.id">{{ m.id }}</option>
        </template>
      </select>
      <p v-if="modelState === 'loading'" class="pv-help" aria-live="polite">Loading models…</p>
      <p v-else-if="modelState === 'ok' && models.length > 0" class="pv-help">
        {{ models.length }} model{{ models.length === 1 ? '' : 's' }} found
      </p>
      <p v-if="modelState === 'error' && !keyError" class="pv-msg pv-msg--bad" role="alert">
        <Icon name="triangle-alert" :size="16" />
        {{ modelError }}
      </p>
    </div>

    <div class="pv-field">
      <div class="pv-label-row">
        <label for="pvCtx">Context window</label>
        <span v-if="contextMax != null" class="pv-ctx-value">
          {{ formatTokens(sliderValue) }} of {{ formatTokens(contextMax) }} tokens
        </span>
      </div>
      <input
        v-if="contextMax != null"
        id="pvCtx"
        type="range"
        :min="sliderMin"
        :max="contextMax"
        :step="1000"
        :value="sliderValue"
        @input="onCtxInput"
      />
      <template v-else>
        <p v-if="isEdit && editing?.context_window != null" class="pv-ctx-value">
          {{ formatTokens(editing.context_window) }} tokens
        </p>
        <p class="pv-help">Chalie measures it when you connect.</p>
      </template>
    </div>

    <div class="pv-actions">
      <button type="submit" class="btn btn-primary pv-actions-main" :disabled="saveDisabled || saving">
        <Icon v-if="saving" name="loader-circle" :size="16" class="spinning" />
        {{ saving ? 'Checking…' : isEdit ? 'Save' : 'Connect' }}
      </button>
      <button type="button" class="btn" :disabled="testing" @click="testConnection">
        {{ testing ? 'Testing…' : 'Test' }}
      </button>
      <button type="button" class="btn pv-ghost" @click="emit('cancel')">Cancel</button>
      <span class="pv-spacer" />
      <button
        v-if="isEdit"
        type="button"
        class="btn pv-ghost pv-danger"
        :disabled="!canDelete"
        @click="deleteAsked = true"
      >
        <Icon name="trash-2" :size="16" />
        Delete
      </button>
    </div>

    <p
      v-if="testOutcome"
      :class="['pv-test-result', testOutcome.ok ? 'pv-test-result--ok' : 'pv-test-result--bad']"
      aria-live="polite"
    >
      <Icon :name="testOutcome.ok ? 'check' : 'triangle-alert'" :size="16" />
      {{ testOutcome.message }}
    </p>

    <p v-if="saveError" class="pv-msg pv-msg--bad" role="alert">
      <Icon name="triangle-alert" :size="16" />
      {{ saveError }}
    </p>

    <template v-if="isEdit">
      <p v-if="!canDelete" class="pv-msg pv-msg--muted">
        <Icon name="triangle-alert" :size="16" />
        In use as {{ heldRoles.length > 1 ? heldRoles.slice(0, -1).join(', ') + ' and ' : ''
        }}{{ heldRoles[heldRoles.length - 1] }}. Pick another provider for that job before
        deleting.
      </p>
      <div v-if="deleteAsked" class="pv-delete-box">
        <p>Delete “{{ editing?.name }}”? This cannot be undone.</p>
        <div class="pv-delete-buttons">
          <button type="button" class="btn btn-danger" :disabled="deleting" @click="doDelete">
            Delete
          </button>
          <button type="button" class="btn" @click="deleteAsked = false; deleteError = ''">
            Keep it
          </button>
        </div>
        <p v-if="deleteError" class="pv-msg pv-msg--bad" role="alert">
          <Icon name="triangle-alert" :size="16" />
          {{ deleteError }}
        </p>
      </div>
    </template>

    <p v-if="!isEdit" class="pv-msg pv-msg--muted">
      When you connect, Chalie checks the model: context window, image support and image limit.
      This can take a while.
    </p>
  </form>
</template>

<style scoped>
.pv-form {
  padding: 20px;
  max-width: 620px;
  border-radius: var(--radius-card);
  background: var(--surface);
}

.pv-form-title {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-bottom: 20px;
}

.pv-form-title h3 {
  margin: 0;
  font-size: var(--fs-title);
  font-weight: 700;
}

.pv-form-avatar {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 36px;
  height: 36px;
  flex-shrink: 0;
  border-radius: var(--radius);
  background: var(--pink);
  color: var(--on-pink);
  font-size: var(--fs-body);
  font-weight: 700;
}

.pv-form-sub {
  margin: 2px 0 0;
  color: var(--muted);
  font-size: var(--fs-body);
}

.pv-edit-info {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
  margin-bottom: 16px;
  padding: 8px 12px;
  border-radius: var(--radius);
  background: var(--surface-2);
  font-size: var(--fs-body);
  color: var(--muted);
}

.pv-edit-pills {
  display: flex;
  gap: 4px;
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

.pv-edit-vision {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.pv-edit-vision--off {
  opacity: 0.4;
}

.pv-edit-warn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--ask-text);
}

.pv-field {
  margin-bottom: 16px;
}

.pv-field label {
  display: block;
  margin-bottom: 4px;
  font-size: var(--fs-mono);
  font-weight: 600;
  color: var(--muted);
}

.pv-label-row {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-bottom: 4px;
}

.pv-label-row label {
  margin-bottom: 0;
}

.pv-refresh-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  padding: 0;
  border: 0;
  border-radius: var(--radius);
  background: transparent;
  color: var(--muted);
  cursor: pointer;
}

.pv-refresh-btn:hover:not(:disabled) {
  background: var(--cell);
  color: var(--text);
}

.pv-refresh-btn:disabled {
  cursor: default;
  opacity: 0.6;
}

.pv-mono-input {
  font-family: var(--font-mono);
  font-size: var(--fs-mono);
}

.pv-model-select {
  font-family: var(--font-mono);
  font-size: var(--fs-mono);
}

.pv-input--err {
  border-color: var(--deny-text);
}

.pv-help {
  margin: 4px 0 0;
  color: var(--muted);
  font-size: var(--fs-body);
}

.pv-ctx-value {
  font-size: var(--fs-mono);
  color: var(--muted);
  margin: 0;
}

.pv-label-row .pv-ctx-value {
  margin: 0;
}

input[type='range'] {
  width: 100%;
  accent-color: var(--pink);
}

.pv-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 24px;
}

.pv-spacer {
  flex: 1;
}

.pv-ghost {
  background: transparent;
}

.pv-ghost:hover:not(:disabled) {
  background: var(--cell);
}

.pv-danger {
  color: var(--deny-text);
}

.pv-test-result {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 12px 0 0;
  font-size: var(--fs-body);
}

.pv-test-result--ok {
  color: var(--allow-text);
}

.pv-test-result--bad {
  color: var(--deny-text);
}

.pv-msg {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 8px 0 0;
  font-size: var(--fs-body);
}

.pv-msg--bad {
  color: var(--deny-text);
}

.pv-msg--muted {
  color: var(--muted);
}

.pv-delete-box {
  margin-top: 12px;
  padding: 12px;
  border-radius: var(--radius);
  background: var(--surface-2);
}

.pv-delete-box p {
  margin: 0 0 10px;
}

.pv-delete-buttons {
  display: flex;
  gap: 8px;
}

.pv-delete-box .pv-msg {
  margin-top: 10px;
}

@media (max-width: 860px) {
  .pv-form {
    padding: 16px;
    max-width: none;
  }
}

@media (max-width: 640px) {
  .pv-actions {
    flex-wrap: wrap;
  }

  .pv-actions-main {
    flex: 1 0 100%;
  }
}
</style>