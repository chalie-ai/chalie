<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed, onUnmounted, reactive, ref } from 'vue';
import type { Capability, CapabilityField, CapabilityStatus, SetupFailureReason } from '../api/capabilities';
import { capabilities } from '../api/capabilities';
import { apiErrorMessage } from '../api/http';
import { HttpError, LoadingSkeleton } from '@chalie/shared';
import { useToast } from '../composables/useToast';
import { useBrainResource } from '../composables/useBrainResource';
import ToggleSwitch from '../ui/ToggleSwitch.vue';

const { show: showToast } = useToast();

const {
  data: caps,
  loading,
  reload: load,
} = useBrainResource(async () => await capabilities.list(), {
  initial: [] as Capability[],
  failMsg: 'Failed to load capabilities',
});

const viewMode = ref<'list' | 'form'>('list');
const formCap = ref<Capability | null>(null);
const formConnected = ref(false);
const textValues = reactive<Record<string, string>>({});
const boolValues = reactive<Record<string, boolean>>({});
const formError = ref<string | null>(null);
const waitingNote = ref<string | null>(null);
const waitingCode = ref<string | null>(null);

const STATUS_POLL_MS = 3000;
let statusTimer: ReturnType<typeof setTimeout> | null = null;

function stopWaiting(): void {
  if (statusTimer) clearTimeout(statusTimer);
  statusTimer = null;
  waitingNote.value = null;
  waitingCode.value = null;
}

onUnmounted(stopWaiting);

function isConnected(c: Capability): boolean {
  return !!(c.connected || c.status === 'connected');
}

function isAvailable(c: Capability): boolean {
  return c.available !== false;
}

const formFields = computed<CapabilityField[]>(() => formCap.value?.fields ?? []);

async function openForm(c: Capability): Promise<void> {
  stopWaiting();
  formError.value = null;
  formCap.value = c;
  formConnected.value = isConnected(c);

  let config: Record<string, unknown> = {};
  if (formConnected.value) {
    try {
      const d = await capabilities.get(c.id);
      config = (d.config ?? d.settings ?? d ?? {}) as Record<string, unknown>;
    } catch {}
  }

  if (formCap.value !== c) return;

  for (const key of Object.keys(textValues)) delete textValues[key];
  for (const key of Object.keys(boolValues)) delete boolValues[key];

  for (const f of c.fields ?? []) {
    if (f.type === 'checkbox') {
      boolValues[f.name] = config[f.name] !== undefined ? !!config[f.name] : !!f.default;
    } else if (f.type === 'password') {
      textValues[f.name] = '';
    } else {
      textValues[f.name] = String(config[f.name] ?? f.default ?? '');
    }
  }

  viewMode.value = 'form';
}

function closeForm(): void {
  const tried = waitingNote.value !== null || formError.value !== null;
  stopWaiting();
  viewMode.value = 'list';
  if (tried) void load();
}

function clearSecrets(): void {
  for (const f of formFields.value) if (f.type === 'password') textValues[f.name] = '';
}

async function failureNote(id: string): Promise<string | null> {
  try {
    const s = await capabilities.status(id);
    return s.connected || s.pending ? null : (s.status_note ?? null);
  } catch {
    return null;
  }
}

const SETUP_FAILURES: Record<SetupFailureReason, string> = {
  credentials_rejected: 'The server rejected these credentials. Check them and try again.',
  certificate_untrusted: "The server's certificate isn't trusted. If it uses a self-signed certificate, turn off Verify SSL.",
  unreachable: "Couldn't reach the server. Check the URL and that the server is on.",
  invalid_configuration: "These settings weren't accepted. Check each field and try again.",
};

function setupFailure(e: unknown): string | null {
  if (!(e instanceof HttpError)) return null;
  const reason = (e.body as { reason?: string } | null | undefined)?.reason;
  if (reason === undefined || !Object.hasOwn(SETUP_FAILURES, reason)) return null;
  return SETUP_FAILURES[reason as SetupFailureReason];
}

async function submit(): Promise<void> {
  const cap = formCap.value;
  if (!cap) return;
  const body: Record<string, unknown> = {};
  for (const f of formFields.value) {
    const text = textValues[f.name] ?? '';
    if (f.type === 'checkbox') body[f.name] = !!boolValues[f.name];
    else body[f.name] = f.type === 'password' ? text : text.trim();
  }
  formError.value = null;
  try {
    await capabilities.setup(cap.id, body);
  } catch (e) {
    formError.value = (await failureNote(cap.id)) ?? setupFailure(e) ?? apiErrorMessage(e, 'Setup failed');
    clearSecrets();
    return;
  }
  await followSetup(cap);
}

async function followSetup(cap: Capability): Promise<void> {
  statusTimer = null;
  let s: CapabilityStatus;
  try {
    s = await capabilities.status(cap.id);
  } catch (e) {
    waitingNote.value = null;
    waitingCode.value = null;
    formError.value = apiErrorMessage(e, 'Could not read the setup status');
    return;
  }
  if (formCap.value !== cap || viewMode.value !== 'form') return;
  if (s.pending) {
    waitingNote.value = s.status_note ?? 'Waiting for the setup to be confirmed…';
    waitingCode.value = s.setup_code ?? null;
    statusTimer = setTimeout(() => void followSetup(cap), STATUS_POLL_MS);
    return;
  }
  waitingNote.value = null;
  waitingCode.value = null;
  if (s.connected) {
    showToast(formConnected.value ? 'Settings saved' : 'Capability connected', 'success');
    viewMode.value = 'list';
    await load();
    return;
  }
  formError.value = s.status_note ?? 'Setup failed';
  clearSecrets();
}

async function cancelSetup(c: Capability): Promise<void> {
  stopWaiting();
  try {
    await capabilities.disconnect(c.id);
  } catch (e) {
    showToast(e instanceof HttpError ? 'Failed to cancel the setup' : 'Network error', 'error');
  }
  viewMode.value = 'list';
  await load();
}

async function disconnect(c: Capability): Promise<void> {
  try {
    await capabilities.disconnect(c.id);
    showToast('Capability disconnected', 'success');
    await load();
  } catch (e) {
    showToast(e instanceof HttpError ? 'Failed to disconnect' : 'Network error', 'error');
  }
}
</script>

<template>
  <div class="panel-header">
    <h2>Capabilities</h2>
  </div>

  <p class="panel-desc">
    Connections here are yours alone. Other people on this Chalie connect their own.
  </p>

  <LoadingSkeleton v-if="loading" class="loading" :rows="4" />

  <template v-else-if="viewMode === 'form' && formCap">
    <div class="provider-form-page">
      <div class="form-page-header">
        <button class="btn btn-sm back-btn" @click="closeForm">
          <Icon name="chevron-left" :size="16" /> Back
        </button>
        <h3>{{ formCap.name }} {{ formConnected ? 'Settings' : 'Setup' }}</h3>
      </div>
      <template v-if="waitingNote">
        <p class="wizard-hint">{{ waitingNote }}</p>
        <p v-if="waitingCode" class="setup-code">{{ waitingCode }}</p>
        <p class="wizard-hint">Waiting…</p>
        <div class="form-actions">
          <button type="button" class="btn" @click="cancelSetup(formCap)">Cancel</button>
        </div>
      </template>
      <template v-else>
        <p v-if="formCap.description" class="wizard-hint">{{ formCap.description }}</p>
        <p v-if="formError" class="wizard-hint wizard-error" role="alert">{{ formError }}</p>
        <form @submit.prevent="submit">
          <template v-for="f in formFields" :key="f.name">
            <div v-if="f.type === 'checkbox'" class="form-group">
              <ToggleSwitch v-model="boolValues[f.name]" :label="f.label" />
            </div>

            <div v-else-if="f.type === 'textarea'" class="form-group">
              <label :for="'cap-field-' + f.name">{{ f.label }}</label>
              <textarea
                :id="'cap-field-' + f.name"
                v-model="textValues[f.name]"
                rows="4"
                :placeholder="f.placeholder ?? ''"
              ></textarea>
            </div>

            <div v-else class="form-group">
              <label :for="'cap-field-' + f.name">{{ f.label }}</label>
              <input
                :id="'cap-field-' + f.name"
                v-model="textValues[f.name]"
                :type="f.type === 'password' ? 'password' : 'text'"
                :placeholder="f.placeholder ?? ''"
                :required="!!(f.required && !formConnected)"
              />
            </div>
          </template>

          <div class="form-actions">
            <button type="button" class="btn" @click="closeForm">Cancel</button>
            <button type="submit" class="btn btn-primary">
              {{ formConnected ? 'Save' : 'Connect' }}
            </button>
          </div>
        </form>
      </template>
    </div>
  </template>

  <div v-else-if="caps.length === 0" class="empty-state">
    <div class="empty-icon">
      <Icon name="settings" :size="40" />
    </div>
    <h3>No capabilities</h3>
    <p>No services are configured yet.</p>
  </div>

  <div v-else class="caps-grid">
    <div
      v-for="c in caps"
      :key="c.id"
      class="cap-card"
      :class="{ connected: isConnected(c), unavailable: !isAvailable(c) }"
    >
      <div class="cap-body">
        <div class="cap-header">
          <div class="cap-name">{{ c.name }}</div>
          <span class="status-dot" :class="{ active: isConnected(c) }"></span>
        </div>
        <div class="cap-meta">{{ c.platform || '' }}</div>
        <div v-if="c.version" class="cap-version">{{ c.version }}</div>
        <div v-if="c.status_note" class="cap-meta">{{ c.status_note }}</div>
        <div v-if="c.setup_code" class="setup-code setup-code--card">{{ c.setup_code }}</div>
      </div>
      <div v-if="isAvailable(c) && isConnected(c)" class="cap-actions row-actions">
        <button type="button" class="icon-btn" aria-label="Edit" title="Edit" @click="openForm(c)">
          <Icon name="pencil" :size="16" />
        </button>
        <button
          type="button"
          class="icon-btn icon-btn--danger"
          aria-label="Disconnect"
          title="Disconnect"
          @click="disconnect(c)"
        >
          <Icon name="unplug" :size="16" />
        </button>
      </div>
      <button
        v-else-if="isAvailable(c)"
        type="button"
        class="cap-actions icon-btn"
        aria-label="Setup"
        title="Setup"
        @click="openForm(c)"
      >
        <Icon name="settings" :size="16" />
      </button>
      <p v-if="!isAvailable(c)" class="cap-unavailable">{{ c.unavailable_reason }}</p>
    </div>
  </div>
</template>

<style scoped>
.cap-actions {
  display: flex;
  gap: 6px;
}
</style>
