<script setup lang="ts">
import { computed, ref } from 'vue';
import { useAsyncResource, LoadingSkeleton } from '@chalie/shared';
import { Lock, Network } from '@lucide/vue';
import ToggleSwitch from '../ui/ToggleSwitch.vue';
import { useToast } from '../composables/useToast';
import { useConfirm } from '../composables/useConfirm';
import { useBrainAction } from '../composables/useBrainAction';
import type { NetworkConfig } from '../api/system';
import { system } from '../api/system';

const { show: showToast } = useToast();
const { confirm } = useConfirm();
const { run } = useBrainAction();

/**
 * The idle windows the Brain offers, as the days the backend stores and the
 * words a person reads. The sweep's choices live here and in the route's
 * Literal, and nothing else decides them.
 */
const IDLE_WINDOWS = [
  { days: 1, label: '1 day' },
  { days: 3, label: '3 days' },
  { days: 5, label: '5 days' },
  { days: 7, label: '1 week' },
  { days: 14, label: '2 weeks' },
  { days: 30, label: '1 month' },
  { days: 90, label: '3 months' },
] as const;

const idleDays = ref<number | null>(null);

const restarting = ref(false);

const domain = ref('');
const sslEnabled = ref(false);
const sslCertPresent = ref(false);
const sslCertFile = ref<File | null>(null);
const sslKeyFile = ref<File | null>(null);

const sslSaveBlocked = computed(
  () =>
    (sslEnabled.value && !sslCertPresent.value && !sslCertFile.value) ||
    !!sslCertFile.value !== !!sslKeyFile.value,
);

const { loading } = useAsyncResource(
  async (): Promise<void> => {
    const cfg: NetworkConfig = await system.getNetwork();
    domain.value = cfg.deployment_domain;
    sslEnabled.value = cfg.ssl_enabled;
    sslCertPresent.value = cfg.ssl_cert_present;
    idleDays.value = await system.getAutoArchive();
  },
  { initial: undefined, onError: () => showToast('Failed to load system settings', 'error') },
);

function onCertChosen(e: Event): void {
  sslCertFile.value = (e.target as HTMLInputElement).files?.[0] ?? null;
}

function onKeyChosen(e: Event): void {
  sslKeyFile.value = (e.target as HTMLInputElement).files?.[0] ?? null;
}

async function setIdleWindow(value: string): Promise<void> {
  const days = value === '' ? null : Number(value);
  const { ok, data } = await run(() => system.setAutoArchive(days), {
    success: 'Idle-thread archiving updated',
    failMsg: 'Failed to set idle-thread archiving',
    networkMsg: 'Failed to set idle-thread archiving',
  });
  if (ok) idleDays.value = data;
}

async function save(): Promise<void> {
  const desc = sslEnabled.value
    ? 'Saving will restart Chalie (~15 s) and serve the site over https — after the restart, reconnect at https://<your-host>.'
    : 'Saving will restart Chalie (~15 s). The page will reconnect automatically.';

  const ok = await confirm({
    title: 'Restart required',
    desc,
    confirmLabel: 'Save & Restart',
    confirmClass: 'btn-primary',
  });
  if (!ok) return;

  restarting.value = true;
  try {
    const result = await system.saveNetwork({
      deployment_domain: domain.value.trim(),
      ssl_enabled: sslEnabled.value,
      ssl_cert: sslCertFile.value ?? undefined,
      ssl_key: sslKeyFile.value ?? undefined,
    });
    showToast('Chalie is restarting… reconnecting', 'success', { duration: 15000 });
    setTimeout(() => {
      if (result.ssl_enabled) {
        window.location.href = 'https://' + window.location.host + window.location.pathname;
      } else {
        window.location.reload();
      }
    }, 4000);
  } catch (e) {
    restarting.value = false;
    showToast(e instanceof Error ? e.message : 'Save failed', 'error');
  }
}
</script>

<template>
  <div class="panel-header">
    <h2><Network :size="16" /> System</h2>
  </div>

  <LoadingSkeleton v-if="loading" class="loading" :rows="4" />

  <div v-else-if="restarting" class="network-restart-banner">
    <Lock :size="16" />
    <span>Chalie is restarting… the page will reconnect automatically.</span>
  </div>

  <div v-else class="brain-overview">
    <!-- Domain card -->
    <section>
      <h4 class="section-head">Domain</h4>
      <p class="panel-desc">
        The public domain Chalie is served from. Used for CORS: leave blank to allow same-origin
        requests only, or set to your external domain (e.g. <code>chalie.example.com</code>) to
        allow cross-origin access.
      </p>
      <label class="form-label">
        Deployment domain
        <input
          v-model="domain"
          type="text"
          class="form-input"
          placeholder="e.g. chalie.example.com (blank = same-origin only)"
        />
      </label>
      <button class="btn" @click="save"><Network :size="16" /> Save Domain</button>
    </section>

    <!-- SSL / TLS card -->
    <section>
      <h4 class="section-head">SSL / TLS</h4>
      <p class="panel-desc">
        Enable HTTPS. Upload a PEM certificate and private key. After saving, Chalie restarts and
        the site switches to <code>https://</code> — you will need to reconnect at the new address.
      </p>

      <div class="network-toggle-row">
        <ToggleSwitch v-model="sslEnabled" label="Enable SSL" />
      </div>

      <div class="network-cert-status">
        <span v-if="sslCertPresent" class="badge badge-success">Certificate on file</span>
        <span v-else class="badge badge-muted">No certificate uploaded</span>
      </div>

      <label class="form-label">
        Certificate (PEM)
        <input type="file" class="form-input" accept=".pem,.crt,.cer" @change="onCertChosen" />
      </label>

      <label class="form-label">
        Private key (PEM)
        <input type="file" class="form-input" accept=".pem,.key" @change="onKeyChosen" />
      </label>

      <p v-if="sslSaveBlocked" class="network-ssl-warn">
        Upload both a certificate and a private key — or keep the existing certificate on file —
        before saving.
      </p>

      <button class="btn" :disabled="sslSaveBlocked" @click="save">
        <Lock :size="16" /> Save SSL Settings
      </button>
    </section>

    <!-- Idle threads card -->
    <section>
      <h4 class="section-head">Archive idle threads</h4>
      <p class="panel-desc">
        Archive a chat thread once nothing has happened in it — no message, no tool call — for this
        long. Archived threads leave your thread list and can be brought back at any time; one still
        working, or waiting on a subagent, is never touched.
      </p>
      <div class="form-group">
        <select
          class="role-select"
          aria-label="Archive idle threads"
          :value="idleDays === null ? '' : String(idleDays)"
          @change="setIdleWindow(($event.target as HTMLSelectElement).value)"
        >
          <option value="">Off</option>
          <option v-for="choice in IDLE_WINDOWS" :key="choice.days" :value="String(choice.days)">
            After {{ choice.label }}
          </option>
        </select>
      </div>
    </section>
  </div>
</template>

<style scoped>
.network-toggle-row {
  display: flex;
  align-items: center;
  gap: 10px;
  margin: 12px 0 8px;
}

.network-cert-status {
  margin-bottom: 12px;
}

.network-ssl-warn {
  color: var(--deny-text);
  background: var(--surface);
  padding: 8px 12px;
  margin: 8px 0;
  text-align: left;
}

.network-restart-banner {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 20px 24px;
  background: var(--surface);
  color: var(--ask-text);
  font-weight: 500;
}
</style>
