export type UsageWindow = 'hour' | 'day' | 'week' | 'month' | 'lifetime';

export interface BucketValue {
  input: number;
  output: number;
}

export interface SlotRow {
  bucket: string;
  label: string;
  input: number;
  output: number;
}

const MONTH_NAMES = [
  'Jan',
  'Feb',
  'Mar',
  'Apr',
  'May',
  'Jun',
  'Jul',
  'Aug',
  'Sep',
  'Oct',
  'Nov',
  'Dec',
];
const DAY_NAMES = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
const TABLE_HEADERS: Record<string, string> = {
  hour: 'Hour',
  day: 'Hour',
  week: 'Day',
  month: 'Day',
  lifetime: 'Month',
};

export function fmtTokens(n: number): string {
  if (n >= 1000000000) return `${(n / 1000000000).toFixed(1)}B`;
  if (n >= 1000000) return `${(n / 1000000).toFixed(1)}M`;
  if (n >= 1000) return `${(n / 1000).toFixed(1)}K`;
  return String(n);
}

function buildLifetimeSlots(bm: Record<string, BucketValue>, now: Date): SlotRow[] {
  const keys = Object.keys(bm).sort();
  if (keys.length === 0) return [];
  const monthAgg: Record<string, BucketValue> = {};
  for (const [k, v] of Object.entries(bm)) {
    const mk = k.slice(0, 7);
    if (!monthAgg[mk]) monthAgg[mk] = { input: 0, output: 0 };
    monthAgg[mk].input += v.input;
    monthAgg[mk].output += v.output;
  }
  const slots: SlotRow[] = [];
  let [y, m] = keys[0].slice(0, 7).split('-').map(Number) as [number, number];
  const endY = now.getUTCFullYear();
  const endM = now.getUTCMonth() + 1;
  while (y < endY || (y === endY && m <= endM)) {
    const mk = `${y}-${String(m).padStart(2, '0')}`;
    const label = `${MONTH_NAMES[m - 1]} ${String(y).slice(2)}`;
    const d = monthAgg[mk] ?? { input: 0, output: 0 };
    slots.push({ bucket: mk, label, input: d.input, output: d.output });
    if (++m > 12) {
      m = 1;
      y++;
    }
  }
  return slots;
}

function bucketLabel(window: UsageWindow, bucket: string): string {
  if (window === 'hour' || window === 'day') return bucket.slice(11, 16);
  const [y, mm, dd] = bucket.split('-');
  if (window === 'week') {
    const day = new Date(Date.UTC(Number(y), Number(mm) - 1, Number(dd))).getUTCDay();
    return `${DAY_NAMES[day]} ${dd}/${mm}`;
  }
  return `${dd} ${MONTH_NAMES[Number(mm) - 1]}`;
}

export function buildTableSlots(
  bm: Record<string, BucketValue>,
  window: UsageWindow,
  periods: string[],
  today: string,
): SlotRow[] {
  if (window === 'lifetime') return buildLifetimeSlots(bm, new Date(`${today}T00:00:00Z`));
  return periods.map((bucket) => {
    const d = bm[bucket] ?? { input: 0, output: 0 };
    return { bucket, label: bucketLabel(window, bucket), input: d.input, output: d.output };
  });
}

export function tableHeaderFor(window: UsageWindow): string {
  return TABLE_HEADERS[window] ?? 'Date';
}
