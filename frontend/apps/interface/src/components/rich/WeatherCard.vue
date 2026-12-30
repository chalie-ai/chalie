<script setup lang="ts">
import { Icon } from '@chalie/shared';
import type { IconName } from '@chalie/shared';
import { computed } from 'vue';
import { renderMarkup } from '../../composables/useMarkup';
import { DAYS, parseDate, formatClock, wallClockNow } from '../../utils/time';

export interface WeatherPayload {
  location?: string;
  temperature_c?: number;
  feels_like_c?: number;
  condition?: string;
  humidity_pct?: number;
  wind_kmh?: number;
  wind_direction?: string;
  uv_index?: number | null;
  is_daylight?: boolean;
  forecast_tomorrow_precip_chance_pct?: number;
  sunrise?: string;
  sunset?: string;
  hourly?: Array<{
    hour: number;
    temp_c: number;
    code?: number;
  }>;
  time_zone?: string;
}

const props = defineProps<{ payload: WeatherPayload; synthesis?: string }>();

const now = wallClockNow(props.payload.time_zone);

function pickPhase(
  now: Date,
  sunrise: string | undefined,
  sunset: string | undefined,
): 'dawn' | 'day' | 'sunset' | 'night' {
  const sr = parseDate(sunrise);
  const ss = parseDate(sunset);
  if (!sr || !ss) {
    return now.getUTCHours() >= 6 && now.getUTCHours() < 20 ? 'day' : 'night';
  }

  const t = now.getTime();
  const ms = 60 * 60 * 1000;
  if (t >= sr.getTime() - ms && t < sr.getTime() + ms) return 'dawn';
  if (t >= ss.getTime() - ms && t < ss.getTime() + ms) return 'sunset';
  if (t >= sr.getTime() && t < ss.getTime()) return 'day';
  return 'night';
}

const phase = computed<'dawn' | 'day' | 'sunset' | 'night'>(() =>
  pickPhase(now, props.payload.sunrise, props.payload.sunset),
);

const isNight = computed<boolean>(() => {
  const daylight = props.payload.is_daylight;
  return daylight != null ? !daylight : phase.value === 'night';
});

const roundedTemp = computed<number>(() => Math.round(props.payload.temperature_c ?? 0));

const dayLabel = computed<string>(() => DAYS[now.getUTCDay()]);

const timeLabel = computed<string>(() => formatClock(now));

const subline = computed<string>(() => {
  const feels =
    props.payload.feels_like_c == null
      ? null
      : `feels ${Math.round(props.payload.feels_like_c)}°`;
  return [props.payload.condition, feels].filter(Boolean).join(' · ');
});

const captionHtml = computed<string>(() => (props.synthesis ? renderMarkup(props.synthesis) : ''));

const fallbackCaption = computed<string>(() => {
  if (props.synthesis) return '';
  const loc = props.payload.location || 'your area';
  const feels =
    props.payload.feels_like_c == null
      ? ''
      : ` Feels like ${Math.round(props.payload.feels_like_c)}°.`;
  if (phase.value === 'sunset') return `Golden hour in ${loc}.${feels}`;
  if (phase.value === 'dawn') return `Sun's coming up over ${loc}.${feels}`;
  if (phase.value === 'night') return `Quiet night in ${loc}.${feels}`;
  return `${props.payload.condition || 'Steady weather'} in ${loc}.${feels}`;
});

const conditionIcon = computed<IconName>(() => {
  const t = (props.payload.condition || '').toLowerCase();
  if (t.includes('thunder')) return 'cloud-lightning';
  if (t.includes('mainly clear') || t.includes('partly')) return isNight.value ? 'cloud-moon' : 'cloud-sun';
  if (t.includes('clear') || t.includes('sunny')) return isNight.value ? 'moon' : 'sun';
  if (t.includes('overcast') || t.includes('cloud')) return 'cloud';
  if (t.includes('fog') || t.includes('mist')) return 'cloud-fog';
  if (t.includes('snow') || t.includes('sleet')) return 'cloud-snow';
  if (t.includes('drizzle')) return 'cloud-drizzle';
  if (t.includes('rain') || t.includes('shower')) return 'cloud-rain';
  return 'cloud';
});

function astroMinute(s: string | undefined, fallbackHour: number): number {
  const m = /T(\d{2}):(\d{2})/.exec(s ?? '');
  return m ? Number(m[1]) * 60 + Number(m[2]) : fallbackHour * 60;
}

function wmoGlyph(code: number | undefined, night: boolean): IconName | null {
  if (code == null) return null;
  if (code === 0) return night ? 'moon' : 'sun';
  if (code === 1 || code === 2) return night ? 'cloud-moon' : 'cloud-sun';
  if (code === 3) return 'cloud';
  if (code === 45 || code === 48) return 'cloud-fog';
  if (code >= 51 && code <= 57) return 'cloud-drizzle';
  if ((code >= 61 && code <= 67) || (code >= 80 && code <= 82)) return 'cloud-rain';
  if ((code >= 71 && code <= 77) || code === 85 || code === 86) return 'cloud-snow';
  if (code >= 95 && code <= 99) return 'cloud-lightning';
  return 'cloud';
}

interface HourCell {
  hour: number;
  temp_c: number;
  isCurrent: boolean;
  isPeak: boolean;
  icon: IconName | null;
}

const hourCells = computed<HourCell[]>(() => {
  const hourly = props.payload.hourly;
  if (!hourly || hourly.length === 0) return [];

  const max = Math.max(...hourly.map((h) => h.temp_c));
  const currentHour = now.getUTCHours();
  const rise = astroMinute(props.payload.sunrise, 6);
  const set = astroMinute(props.payload.sunset, 20);

  return hourly.map((h) => ({
    hour: h.hour,
    temp_c: h.temp_c,
    isCurrent: h.hour === currentHour,
    isPeak: h.temp_c === max,
    icon: wmoGlyph(
      h.code,
      rise <= set
        ? h.hour * 60 < rise || h.hour * 60 >= set
        : h.hour * 60 >= set && h.hour * 60 < rise,
    ),
  }));
});

const chips = computed<Array<{ icon: IconName; label: string }>>(() => {
  const p = props.payload;
  const out: Array<{ icon: IconName; label: string }> = [];
  if (p.wind_kmh != null) {
    out.push({
      icon: 'wind',
      label: `${p.wind_kmh} km/h${p.wind_direction ? ` ${p.wind_direction}` : ''}`,
    });
  }
  if (p.humidity_pct != null) out.push({ icon: 'droplets', label: `${p.humidity_pct}%` });
  if (p.uv_index != null) out.push({ icon: 'sun', label: `UV ${p.uv_index}` });
  if (p.forecast_tomorrow_precip_chance_pct != null) {
    out.push({ icon: 'umbrella', label: `${p.forecast_tomorrow_precip_chance_pct}% tmrw` });
  }
  return out;
});
</script>

<template>
  <div class="rich-card weather-card">
    <div class="weather-card__body" :class="{ 'weather-card__body--night': isNight }">
      <div class="weather-card__readout">
        <div class="weather-card__temp-col">
          <div class="weather-card__temp">{{ roundedTemp }}<sup>°</sup></div>
          <div v-if="subline" class="weather-card__subline">{{ subline }}</div>
        </div>

        <div class="weather-card__loc">
          <div>{{ payload.location || '—' }}</div>
          <div>{{ dayLabel }} · {{ timeLabel }}</div>
        </div>
      </div>

      <div v-if="synthesis" class="weather-card__caption" v-html="captionHtml" />
      <div v-else class="weather-card__caption">{{ fallbackCaption }}</div>

      <div v-if="chips.length" class="weather-card__chips">
        <span v-for="chip in chips" :key="chip.label" class="weather-card__chip">
          <Icon :name="chip.icon" :size="14" />
          {{ chip.label }}
        </span>
      </div>

      <Icon :name="conditionIcon" class="weather-card__art" :size="320" />
    </div>

    <div v-if="hourCells.length" class="weather-card__rail">
      <div
        v-for="cell in hourCells"
        :key="cell.hour"
        class="weather-card__hour"
        :class="{
          'weather-card__hour--cur': cell.isCurrent,
          'weather-card__hour--peak': cell.isPeak,
        }"
      >
        <b class="weather-card__hour-temp">{{ cell.temp_c }}°</b>
        <Icon v-if="cell.icon" :name="cell.icon" class="weather-card__hour-icon" :size="18" />
        <span class="weather-card__hour-label">{{ cell.hour }}</span>
      </div>
    </div>
  </div>
</template>

<style scoped lang="scss">

.rich-card.weather-card {
  padding: 0;
  overflow: hidden;
  width: 100%;
  max-width: 100%;
  margin-bottom: var(--space-md);
}

.weather-card__body {
  position: relative;
  overflow: hidden;
  min-height: 220px;
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 18px 22px;
  color: var(--text);
  background: linear-gradient(
    135deg,
    color-mix(in oklab, var(--pink) 26%, var(--bg)),
    color-mix(in oklab, var(--violet) 22%, var(--bg))
  );
}

.weather-card__body--night {
  background: linear-gradient(
    135deg,
    color-mix(in oklab, var(--pink) 14%, var(--bg)),
    color-mix(in oklab, var(--violet) 20%, var(--bg))
  );
}

.weather-card__readout,
.weather-card__chips,
.weather-card__caption {
  position: relative;
  z-index: 1;
}

.weather-card__readout {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
}

.weather-card__temp-col {
  display: flex;
  flex-direction: column;
}

.weather-card__temp {
  font-family: var(--font-display);
  font-size: 3.75rem;
  font-weight: 900;
  letter-spacing: -0.03em;
  line-height: 0.9;
  font-variant-numeric: tabular-nums;

  sup {
    font-size: 1.625rem;
    vertical-align: super;
  }
}

.weather-card__subline {
  margin-top: 10px;
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  letter-spacing: 0.1em;
  text-transform: uppercase;
  color: var(--muted);
}

.weather-card__loc {
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  letter-spacing: 0.1em;
  text-transform: uppercase;
  font-weight: 600;
  text-align: right;
  margin-top: 4px;

  div:last-child {
    font-size: var(--fs-mono);
    font-weight: 400;
    letter-spacing: 0.06em;
    color: var(--muted);
    margin-top: 3px;
  }
}

.weather-card__chips {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.weather-card__chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 5px 9px;
  background: var(--cell);
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  color: var(--text);

  .icon {
    color: var(--muted);
  }
}

.weather-card__caption {
  max-width: 62%;
  font-size: var(--fs-body);
  line-height: 1.55;
  color: var(--text);
}

.weather-card__art {
  position: absolute;
  right: -90px;
  bottom: -120px;
  z-index: 0;
  color: var(--pink);
  filter: drop-shadow(0 0 14px color-mix(in oklab, var(--pink) 70%, transparent));
  pointer-events: none;
}

.weather-card__rail {
  display: grid;
  grid-template-columns: repeat(8, minmax(0, 1fr));
  background: color-mix(in oklab, var(--violet) 9%, var(--surface-2));
}

.weather-card__hour {
  padding: 12px 0 11px;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  text-align: center;

  &--cur {
    background: var(--cell);

    .weather-card__hour-temp,
    .weather-card__hour-icon {
      color: var(--pink-text);
    }
  }

  &--peak .weather-card__hour-temp {
    color: var(--pink-text);
  }
}

[data-theme="light"] .weather-card__hour--cur {
  background: var(--surface);
}

.weather-card__hour-temp {
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  color: var(--text);
  letter-spacing: 0;
}

.weather-card__hour-icon {
  color: var(--muted);
}

.weather-card__hour-label {
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  color: var(--muted);
  font-variant-numeric: tabular-nums;
}
</style>
