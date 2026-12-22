<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import type { UsageResponse } from '../../api/cognition';
import { cognition } from '../../api/cognition';
import { accounts, type Account } from '../../api/accounts';
import { useAccountStore } from '@chalie/shared';
import { useAsyncResource, LoadingSkeleton } from '@chalie/shared';
import EmptyState from '../../ui/EmptyState.vue';
import { type UsageWindow, type BucketValue, type SlotRow, fmtTokens, buildTableSlots, tableHeaderFor } from './usageSlots';

const accountStore = useAccountStore();

const usageWindow = ref<UsageWindow>('day');
const usageAccount = ref<string>(
  accountStore.isMaster ? String(accountStore.account?.id ?? 'all') : '',
);
const accountOptions = ref<Account[]>([]);
const {
  data,
  loading,
  error: loadFailed,
  reload,
} = useAsyncResource<UsageResponse | null>(
  () => cognition.tokenUsage(usageWindow.value, accountStore.isMaster ? usageAccount.value : undefined),
  {
    initial: null,
    guarded: true,
  },
);

onMounted(async () => {
  if (!accountStore.isMaster) return;
  accountOptions.value = await accounts.list().catch(() => [] as Account[]);
});

function selectWindow(w: UsageWindow): void {
  usageWindow.value = w;
  void reload();
}

function selectAccount(id: string): void {
  usageAccount.value = id;
  void reload();
}

interface AccountOption {
  value: string;
  label: string;
}

const accountSelectOptions = computed((): AccountOption[] => {
  if (!accountStore.isMaster) {
    const me = accountStore.account;
    return me ? [{ value: String(me.id), label: me.name || me.username }] : [];
  }
  return [
    { value: 'all', label: 'Everyone' },
    ...accountOptions.value.map((a) => ({ value: String(a.id), label: a.name || a.username })),
  ];
});

const bucketMap = computed((): Record<string, BucketValue> => {
  const entries = data.value?.entries ?? [];
  const map: Record<string, BucketValue> = {};
  for (const e of entries) {
    const b = e.bucket || '';
    if (!map[b]) map[b] = { input: 0, output: 0 };
    map[b].input += e.tokens_input ?? 0;
    map[b].output += e.tokens_output ?? 0;
  }
  return map;
});

const windowLabels: Record<UsageWindow, string> = {
  hour: 'Last Hour',
  day: 'Last 24 Hours',
  week: 'Last 7 Days',
  month: 'Last 30 Days',
  lifetime: 'All Time',
};

const windowTabLabels: Record<UsageWindow, string> = {
  hour: 'Hour',
  day: '24 hours',
  week: '7 days',
  month: '30 days',
  lifetime: 'Lifetime',
};

const usageWindows = Object.keys(windowTabLabels) as UsageWindow[];

interface SummaryCard {
  value: string;
  label: string;
  text?: boolean;
}

const summaryCards = computed((): SummaryCard[] => {
  const rawSummary = data.value?.summary ?? {};
  return [
    {
      value: fmtTokens(rawSummary.total_tokens ?? 0),
      label: windowLabels[usageWindow.value] ?? 'Total Tokens',
    },
    {
      value: rawSummary.cache_hit_pct == null ? 'N/A' : `${rawSummary.cache_hit_pct}%`,
      label: 'Cache Hit Rate',
    },
    { value: fmtTokens(rawSummary.tokens_today ?? 0), label: 'Today' },
    { value: rawSummary.most_active_model || '—', label: 'Top Model', text: true },
  ];
});

interface ChartBar {
  bucket: string;
  label: string;
  input: number;
  output: number;
}

const tableSlots = computed((): SlotRow[] => {
  const usage = data.value;
  if (!usage) return [];
  return buildTableSlots(
    bucketMap.value,
    usageWindow.value,
    usage.periods,
    usage.generated_at.slice(0, 10),
  );
});

const chartData = computed((): ChartBar[] => {
  if ((data.value?.entries ?? []).length === 0) return [];
  return tableSlots.value.map((s) => ({
    bucket: s.bucket,
    label:
      usageWindow.value === 'week' || usageWindow.value === 'month'
        ? s.bucket.slice(5, 10)
        : s.label,
    input: s.input,
    output: s.output,
  }));
});

const chartLabel = computed((): string => {
  const chart = chartData.value;
  if (chart.length === 0) return '';
  const tokensOf = (d: ChartBar): number => d.input + d.output;
  const drawn = chart.reduce((sum, d) => sum + tokensOf(d), 0);
  const total = data.value?.summary?.total_tokens ?? drawn;
  const cached = total - drawn;
  const peak = chart.reduce((top, d) => (tokensOf(d) > tokensOf(top) ? d : top));
  const bars = chart.length === 1 ? '1 bar' : `${chart.length} bars`;
  const period = windowLabels[usageWindow.value].toLowerCase();
  return (
    `Bar chart of input and output tokens, ${period}, ${bars}. ` +
    `Highest bar: ${peak.label}, ${fmtTokens(tokensOf(peak))} tokens. ` +
    `Total: ${fmtTokens(total)} tokens` +
    (cached > 0 ? `, including ${fmtTokens(cached)} cached tokens not shown in the bars.` : '.')
  );
});

const tableHeader = computed((): string => tableHeaderFor(usageWindow.value));

interface ChartColumn {
  bucket: string;
  label: string;
  inputPct: number;
  outputPct: number;
  showLabel: boolean;
}

const MAX_AXIS_LABELS = 7;
const MAX_LIFETIME_AXIS_LABELS = 6;

const chartColumns = computed((): ChartColumn[] => {
  const chart = chartData.value;
  const maxVal = Math.max(...chart.map((d) => d.input + d.output), 1);
  const maxLabels = usageWindow.value === 'lifetime' ? MAX_LIFETIME_AXIS_LABELS : MAX_AXIS_LABELS;
  const showEvery = Math.ceil(chart.length / maxLabels);
  const margin = Math.floor((showEvery - 1) / 2);
  return chart.map((d, i) => ({
    bucket: d.bucket,
    label: d.label,
    inputPct: (d.input / maxVal) * 100,
    outputPct: (d.output / maxVal) * 100,
    showLabel: i % showEvery === margin && chart.length - 1 - i >= margin,
  }));
});
</script>

<template>
  <template v-if="loading"><LoadingSkeleton class="loading" :rows="4" /></template>
  <template v-else-if="loadFailed"><EmptyState message="Failed to load data." /></template>
  <template v-else>
    <div class="records-controls">
      <div id="usageWindowTabs" class="filter-tabs">
        <button
          v-for="w in usageWindows"
          :key="w"
          class="filter-tab"
          :class="{ active: w === usageWindow }"
          @click="selectWindow(w)"
        >
          {{ windowTabLabels[w] }}
        </button>
      </div>
      <select
        v-if="accountSelectOptions.length > 1"
        class="usage-account-select"
        aria-label="Account"
        :value="usageAccount"
        @change="selectAccount(($event.target as HTMLSelectElement).value)"
      >
        <option v-for="opt in accountSelectOptions" :key="opt.value" :value="opt.value">
          {{ opt.label }}
        </option>
      </select>
    </div>

    <div class="stat-grid">
      <div v-for="card in summaryCards" :key="card.label" class="stat-card">
        <div class="lbl">{{ card.label }}</div>
        <div class="stat-value" :class="{ 'stat-text': card.text }">{{ card.value }}</div>
      </div>
    </div>

    <div v-if="chartColumns.length > 0" class="usage-chart-card">
      <div class="chart-legend">
        <span class="legend-output">Output</span>
        <span class="legend-input">Input</span>
      </div>
      <div class="usage-chart" role="img" :aria-label="chartLabel" :style="{ '--columns': chartColumns.length }">
        <div v-for="col in chartColumns" :key="col.bucket" class="usage-col">
          <div class="usage-stack">
            <span class="bar-output" :style="{ height: `${col.outputPct}%` }" />
            <span class="bar-input" :style="{ height: `${col.inputPct}%` }" />
          </div>
          <span class="bar-label">{{ col.showLabel ? col.label : '' }}</span>
        </div>
      </div>
    </div>

    <table v-if="tableSlots.length > 0" class="usage-table">
      <thead>
        <tr>
          <th>{{ tableHeader }}</th>
          <th>Input Tokens</th>
          <th>Output Tokens</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="slot in tableSlots" :key="slot.bucket">
          <td>{{ slot.label }}</td>
          <td class="num">{{ (slot.input || 0).toLocaleString() }}</td>
          <td class="num">{{ (slot.output || 0).toLocaleString() }}</td>
        </tr>
      </tbody>
    </table>
  </template>
</template>

<style scoped>
.usage-account-select {
  width: auto;
  max-width: 220px;
}
</style>
