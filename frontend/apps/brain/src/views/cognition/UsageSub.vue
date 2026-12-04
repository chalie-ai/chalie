<script setup lang="ts">
import { computed, ref } from 'vue';
import type { UsageResponse } from '../../api/cognition';
import { cognition } from '../../api/cognition';
import { capitalize } from '../../utils/format';
import { useAsyncResource, LoadingSkeleton } from '@chalie/shared';
import EmptyState from '../../ui/EmptyState.vue';
import { type UsageWindow, type UsageType, type BucketValue, type SlotRow, USAGE_TYPES, fmtTokens, buildTableSlots, tableHeaderFor } from './usageSlots';

const usageWindow = ref<UsageWindow>('day');
const usageType = ref<UsageType>('all');
const {
  data,
  loading,
  error: loadFailed,
  reload,
} = useAsyncResource<UsageResponse | null>(
  () => cognition.tokenUsage(usageWindow.value, usageType.value === 'all' ? undefined : usageType.value),
  {
    initial: null,
    guarded: true,
  },
);

function selectWindow(w: UsageWindow): void {
  usageWindow.value = w;
  void reload();
}

function selectType(t: UsageType): void {
  usageType.value = t;
  void reload();
}

const bucketMap = computed((): Record<string, BucketValue> => {
  const entries = data.value?.entries ?? [];
  const map: Record<string, BucketValue> = {};
  for (const e of entries) {
    const b = e.bucket || '';
    if (!map[b]) map[b] = { input: 0, output: 0 };
    map[b].input += (e.tokens_input ?? 0) + (e.tokens_cache_read ?? 0);
    map[b].output += (e.tokens_output ?? 0) + (e.tokens_thinking ?? 0);
  }
  return map;
});

const windowLabels: Record<UsageWindow, string> = {
  hour: 'Last Hour',
  day: 'Last 24h',
  week: 'Last 7 Days',
  month: 'Last 30 Days',
  lifetime: 'All Time',
};

const summaryCards = computed(() => {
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
    { value: fmtTokens(rawSummary.tokens_today ?? 0), label: 'Today (UTC)' },
    { value: rawSummary.most_active_model || '—', label: 'Top Model' },
  ];
});

interface ChartBar {
  bucket: string;
  label: string;
  input: number;
  output: number;
}

const chartData = computed((): ChartBar[] => {
  return Object.entries(bucketMap.value)
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([bucket, v]) => ({
      bucket,
      label:
        usageWindow.value === 'hour' || usageWindow.value === 'day'
          ? bucket.slice(11, 16)
          : bucket.slice(5, 10),
      input: v.input,
      output: v.output,
    }));
});

// The table below is cut to calendar periods (today's hours, this month's days),
// so it misses bars the chart shows; the chart carries its own spoken summary.
const chartLabel = computed((): string => {
  const chart = chartData.value;
  if (chart.length === 0) return '';
  const tokensOf = (d: ChartBar): number => d.input + d.output;
  const total = chart.reduce((sum, d) => sum + tokensOf(d), 0);
  const peak = chart.reduce((top, d) => (tokensOf(d) > tokensOf(top) ? d : top));
  const bars = chart.length === 1 ? '1 bar' : `${chart.length} bars`;
  const period = windowLabels[usageWindow.value].toLowerCase();
  return (
    `Bar chart of tokens used, ${period}: ${fmtTokens(total)} in total across ${bars}. ` +
    `Highest bar: ${peak.label}, ${fmtTokens(tokensOf(peak))} tokens.`
  );
});

const tableSlots = computed((): SlotRow[] => buildTableSlots(bucketMap.value, usageWindow.value));

const tableHeader = computed((): string => tableHeaderFor(usageWindow.value));

interface ChartColumn {
  bucket: string;
  label: string;
  inputPct: number;
  outputPct: number;
  showLabel: boolean;
}

// At most this many axis labels, so they stay legible however many bars there are.
const MAX_AXIS_LABELS = 8;

const chartColumns = computed((): ChartColumn[] => {
  const chart = chartData.value;
  const maxVal = Math.max(...chart.map((d) => d.input + d.output), 1);
  const showEvery = Math.ceil(chart.length / MAX_AXIS_LABELS);
  return chart.map((d, i) => ({
    bucket: d.bucket,
    label: d.label,
    inputPct: (d.input / maxVal) * 100,
    outputPct: (d.output / maxVal) * 100,
    showLabel: i % showEvery === 0,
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
          v-for="w in ['hour', 'day', 'week', 'month', 'lifetime'] as const"
          :key="w"
          class="filter-tab"
          :class="{ active: w === usageWindow }"
          @click="selectWindow(w)"
        >
          {{ capitalize(w) }}
        </button>
      </div>
      <div id="usageTypeTabs" class="filter-tabs">
        <button
          v-for="t in USAGE_TYPES"
          :key="t.value"
          class="filter-tab"
          :class="{ active: t.value === usageType }"
          @click="selectType(t.value)"
        >
          {{ t.label }}
        </button>
      </div>
    </div>

    <div class="stat-grid">
      <div v-for="card in summaryCards" :key="card.label" class="stat-card">
        <div class="lbl">{{ card.label }}</div>
        <div class="stat-value" :title="card.value">{{ card.value }}</div>
      </div>
    </div>

    <div v-if="chartColumns.length > 0" class="usage-chart-card">
      <div class="chart-legend">
        <span class="legend-output">Output</span>
        <span class="legend-input">Input</span>
      </div>
      <div class="usage-chart" role="img" :aria-label="chartLabel">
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
        <tr v-for="slot in tableSlots" :key="slot.label">
          <td>{{ slot.label }}</td>
          <td class="num">{{ (slot.input || 0).toLocaleString() }}</td>
          <td class="num">{{ (slot.output || 0).toLocaleString() }}</td>
        </tr>
      </tbody>
    </table>
  </template>
</template>
