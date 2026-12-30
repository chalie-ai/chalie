<script setup lang="ts">
import { computed } from 'vue';
import { describeCron } from '@chalie/shared';
import { DAYS, MONTHS, parseDate, formatClock } from '../../utils/time';

export interface SchedulerRecord {
  id: number;
  message: string;
  start_at: string;
  minute?: string;
  hour?: string;
  day?: string;
  month?: string;
  weekday?: string;
}

export interface SchedulerPayload {
  record: SchedulerRecord;
}

const props = defineProps<{
  payload: SchedulerPayload;
  synthesis?: string;
}>();

const record = computed(() => props.payload.record);

const startAt = computed(() => parseDate(record.value.start_at));

const whenDay = computed(() => (startAt.value ? DAYS[startAt.value.getUTCDay()] : '—'));
const whenDate = computed(() => (startAt.value ? String(startAt.value.getUTCDate()) : '—'));
const whenMon = computed(() => (startAt.value ? MONTHS[startAt.value.getUTCMonth()] : ''));

const title = computed(() => record.value.message || props.synthesis || '');

const metaTime = computed(() => (startAt.value ? formatClock(startAt.value) : null));

const cadenceText = computed((): string | null => {
  const r = record.value;
  if (
    r.minute === undefined &&
    r.hour === undefined &&
    r.day === undefined &&
    r.month === undefined &&
    r.weekday === undefined
  ) {
    return null;
  }
  return describeCron(
    r.minute ?? '*',
    r.hour ?? '*',
    r.day ?? '*',
    r.month ?? '*',
    r.weekday ?? '*',
  );
});

const metaText = computed((): string => {
  if (!cadenceText.value) return '';
  return (metaTime.value ? ' · ' : '') + cadenceText.value;
});
</script>

<template>
  <div class="rich-card scheduler-card">
    <div class="scheduler-card__when">
      <div class="scheduler-card__when-day">{{ whenDay }}</div>
      <div class="scheduler-card__when-date">{{ whenDate }}</div>
      <div class="scheduler-card__when-mon">{{ whenMon }}</div>
    </div>

    <div class="scheduler-card__info">
      <h4 class="scheduler-card__title">{{ title }}</h4>
      <div class="scheduler-card__meta">
        <b v-if="metaTime">{{ metaTime }}</b>
        <template v-if="metaText">{{ metaText }}</template>
      </div>
    </div>
  </div>
</template>

<style scoped lang="scss">
.rich-card.scheduler-card {
  max-width: 620px;
}

.scheduler-card {
  display: grid;
  grid-template-columns: 52px minmax(0, 1fr);
  gap: 16px;
  align-items: center;
}

.scheduler-card__when {
  background: var(--cell);
  color: var(--text);
  padding: 6px 4px;
  text-align: center;
}

.scheduler-card__when-day {
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  letter-spacing: 0.16em;
  text-transform: uppercase;
}

.scheduler-card__when-date {
  font-size: var(--fs-title);
  font-weight: 500;
  letter-spacing: -0.03em;
  line-height: 1;
  margin: 2px 0;
}

.scheduler-card__when-mon {
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  letter-spacing: 0.14em;
  text-transform: uppercase;
}

.scheduler-card__info {
  overflow-wrap: anywhere;
}

.scheduler-card__title {
  font-size: var(--fs-body);
  font-weight: 500;
  letter-spacing: -0.005em;
  margin: 0 0 2px;
  color: var(--text);
}

.scheduler-card__meta {
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  color: var(--muted);
  letter-spacing: 0.04em;

  b {
    color: var(--muted);
    font-weight: 500;
  }
}
</style>
