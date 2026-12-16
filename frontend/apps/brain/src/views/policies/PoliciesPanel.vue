<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import type { BlockedEntry, PolicyRow } from '../../api/policies';
import { policies } from '../../api/policies';
import { capitalize, formatDate } from '../../utils/format';
import { HttpError, Icon, LoadingSkeleton, type IconName } from '@chalie/shared';
import { useToast } from '../../composables/useToast';
import { useAccountStore } from '../../stores/account';
import { usePolicyAccountStore } from '../../stores/policyAccount';
import { accounts, type Account } from '../../api/accounts';
import InfoTip from '../../ui/InfoTip.vue';

const props = defineProps<{ channel: 'chat' | 'subconscious' | 'external_agent' }>();

const { show: showToast } = useToast();
const accountStore = useAccountStore();
const scope = usePolicyAccountStore();

const accountOptions = ref<Account[]>([]);

const showAccountPicker = computed(
  (): boolean => accountStore.isMaster && props.channel !== 'external_agent',
);

function scopeAccount(): number | undefined {
  if (!showAccountPicker.value || scope.selected == null) return undefined;
  return scope.selected;
}

const SETTINGS = ['allow', 'ask', 'deny'] as const;

const SETTING_ICONS: Record<(typeof SETTINGS)[number], IconName> = {
  allow: 'check',
  ask: 'circle-question-mark',
  deny: 'circle-slash',
};

const rows = ref<PolicyRow[]>([]);
const blocked = ref<BlockedEntry[]>([]);
const loading = ref(true);
const blockedOpen = ref(false);

interface PolicyCategory {
  cat: string;
  title: string;
  isMcp: boolean;
  rows: { r: PolicyRow; label: string }[];
}

const categories = computed<PolicyCategory[]>(() => {
  const byCat: Record<string, PolicyCategory> = {};
  for (const r of rows.value) {
    if (r.channel !== props.channel) continue;
    const cat = r.group || r.permission.split('.')[0];
    (byCat[cat] ??= {
      cat,
      title: r.group || capitalize(cat.replace(/_/g, ' ')),
      isMcp: !!r.group,
      rows: [],
    }).rows.push({
      r,
      label: r.label || r.permission,
    });
  }
  return Object.values(byCat).sort((a, b) => a.cat.localeCompare(b.cat));
});

async function load(): Promise<void> {
  loading.value = true;
  try {
    const account = scopeAccount();
    const [polRes, blockRes] = await Promise.allSettled([
      policies.list(account),
      policies.blocked(account),
    ]);
    if (polRes.status === 'fulfilled') rows.value = polRes.value;
    if (blockRes.status === 'fulfilled') blocked.value = blockRes.value;
    const networkFailure = [polRes, blockRes].some(
      (r) => r.status === 'rejected' && !(r.reason instanceof HttpError),
    );
    if (networkFailure) showToast('Failed to load policies', 'error');
  } finally {
    loading.value = false;
  }
}

async function setPermission(r: PolicyRow, value: string, name: string): Promise<void> {
  const previous = r.setting;
  r.setting = value;
  try {
    await policies.update(
      { channel: props.channel, permission: r.permission, setting: value },
      scopeAccount(),
    );
    showToast(`${name}: ${capitalize(value)}`, 'success');
  } catch (e) {
    r.setting = previous;
    showToast(e instanceof HttpError ? 'Failed to update policy' : 'Network error', 'error');
  }
}

async function setAll(setting: string): Promise<void> {
  const targets = rows.value.filter((r) => r.channel === props.channel && r.setting !== setting);
  if (targets.length === 0) {
    showToast(`All already ${capitalize(setting)}`, 'success');
    return;
  }
  const results = await Promise.all(
    targets.map((r) =>
      policies
        .update({ channel: props.channel, permission: r.permission, setting }, scopeAccount())
        .then(() => true)
        .catch(() => false),
    ),
  );
  targets.forEach((r, i) => {
    if (results[i]) r.setting = setting;
  });
  const ok = results.filter(Boolean).length;
  if (ok === targets.length) showToast(`All ${ok} set to ${capitalize(setting)}`, 'success');
  else showToast(`Updated ${ok}/${targets.length} — some failed`, 'error');
}

async function initAccountScope(): Promise<void> {
  accountOptions.value = await accounts.list().catch(() => [] as Account[]);
  if (scope.selected == null && accountStore.account) {
    scope.setSelected(accountStore.account.id);
  }
}

function selectAccount(id: string): void {
  scope.setSelected(Number(id));
  void load();
}

onMounted(async () => {
  if (accountStore.isMaster) await initAccountScope();
  await load();
});
</script>

<template>
  <div v-if="showAccountPicker" class="policy-account-bar">
    <select
      class="policy-account-select"
      aria-label="Account"
      :value="scope.selected != null ? String(scope.selected) : ''"
      @change="selectAccount(($event.target as HTMLSelectElement).value)"
    >
      <option v-for="a in accountOptions" :key="a.id" :value="String(a.id)">
        {{ a.name || a.username }}
      </option>
    </select>
  </div>

  <div class="panel-header">
    <h2>
      <span class="panel-header-title">Policies</span>
      <InfoTip
        v-if="channel !== 'chat'"
        text="Nobody answers prompts on this channel — Ask denies the call and tells the model to request access from you."
      />
    </h2>
    <div class="panel-header-actions">
      <div class="policy-bulk" role="group" title="Set every permission in this channel">
        <button
          v-for="v in SETTINGS"
          :key="v"
          class="policy-seg-btn"
          :title="capitalize(v)"
          :aria-label="capitalize(v)"
          @click="setAll(v)"
        >
          <Icon :name="SETTING_ICONS[v]" :size="16" />
        </button>
      </div>
    </div>
  </div>

  <LoadingSkeleton v-if="loading" class="loading" :rows="4" />

  <div v-else class="policies-grid">
    <div v-for="c in categories" :key="c.cat" class="policy-card">
      <h4 class="section-head policy-card-title">
        <span v-if="c.isMcp" class="badge">MCP</span>
        {{ c.title }}
      </h4>
      <div v-for="{ r, label } in c.rows" :key="r.permission" class="policy-row">
        <span class="policy-label">{{ label }}</span>
        <div class="policy-seg" role="group" :aria-label="label" :data-permission="r.permission">
          <button
            v-for="v in SETTINGS"
            :key="v"
            class="policy-seg-btn"
            :class="{ active: v === r.setting }"
            :data-val="v"
            :title="capitalize(v)"
            :aria-label="capitalize(v)"
            :aria-pressed="v === r.setting"
            @click="setPermission(r, v, `${c.title} › ${label}`)"
          >
            <Icon :name="SETTING_ICONS[v]" :size="16" />
          </button>
        </div>
      </div>
    </div>
  </div>

  <div v-if="blocked.length > 0" class="blocked-section">
    <button class="blocked-toggle" @click="blockedOpen = !blockedOpen">
      Blocked Actions Log {{ blockedOpen ? '▴' : '▾' }}
    </button>
    <div v-if="blockedOpen" class="blocked-list">
      <div v-for="(b, idx) in blocked" :key="idx" class="blocked-item">
        <span class="badge badge-danger">{{ b.action_id }}</span>
        <span>{{ b.context }}</span>
        <span class="blocked-reason">{{ b.reason }}</span>
        <span class="blocked-time">{{ formatDate(b.created_at) }}</span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.policy-account-bar {
  display: flex;
  margin-bottom: var(--space-sm);
}

.policy-account-select {
  width: auto;
  max-width: 240px;
}

.policies-grid {
  display: flex;
  flex-direction: column;
  gap: var(--space-md);
}

.policy-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: var(--space-md);
  border-radius: var(--radius-card);
  background: var(--surface);
}

.policy-card-title {
  margin: 0;
}

.policy-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: var(--control-h);
}

.policy-label {
  flex: 1 1 auto;
  min-width: 0;
  font-size: var(--fs-body);
  color: var(--text);
  overflow-wrap: anywhere;
}

.policy-bulk,
.policy-seg {
  display: flex;
  align-items: center;
  gap: 2px;
  flex-shrink: 0;
}

.policy-bulk {
  padding: 2px;
  border-radius: var(--radius-card);
  background: var(--surface);
}

.policy-seg-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: var(--control-h);
  height: var(--control-h);
  border-radius: var(--radius);
  background: transparent;
  color: var(--muted);
}

.policy-seg-btn:hover {
  color: var(--text);
}

.policy-bulk .policy-seg-btn:hover {
  background: var(--cell);
}

.policy-seg-btn.active[data-val='allow'] {
  color: var(--allow-text);
  background: color-mix(in srgb, var(--allow) 22%, transparent);
}

.policy-seg-btn.active[data-val='ask'] {
  color: var(--ask-text);
  background: color-mix(in srgb, var(--ask) 22%, transparent);
}

.policy-seg-btn.active[data-val='deny'] {
  color: var(--deny-text);
  background: color-mix(in srgb, var(--deny) 22%, transparent);
}

@media (max-width: 900px) {
  .panel-header-title {
    display: none;
  }
}
</style>
