<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { webPlatformAdapter } from '@chalie/shared';
import { formatClock, formatDuration, parseDate, wallClockNow } from '../../utils/time';

export interface TimerPayload {
  id: string | number;
  title: string;
  duration_seconds: number;
}

const props = defineProps<{ payload: TimerPayload; synthesis?: string; createdAt?: string | null }>();

const RING_PATH_LENGTH = 100;

const STALE_RELOAD_GRACE_MS = 60 * 1_000;

const ALARM_AUTO_STOP_MS = 30 * 1_000;

function parseAnchor(s: string | undefined | null): number | null {
  if (!s) return null;
  const t = Date.parse(s);
  return Number.isFinite(t) ? t : null;
}

interface AlarmHandle {
  stop(): void;
}

function startAlarm(): AlarmHandle {
  let ctx: AudioContext;
  try {
    ctx = webPlatformAdapter.createAudioContext();
  } catch {
    return { stop() {} };
  }

  let burstTimer: ReturnType<typeof setTimeout> | null = null;
  let alive = true;

  const burst = (): void => {
    if (!alive) return;
    const now = ctx.currentTime;
    for (let i = 0; i < 3; i++) {
      const osc: OscillatorNode = ctx.createOscillator();
      const gain: GainNode = ctx.createGain();
      osc.type = 'sine';
      osc.frequency.value = 880;
      const start = now + i * 0.22;
      const end = start + 0.16;
      gain.gain.setValueAtTime(0, start);
      gain.gain.linearRampToValueAtTime(0.18, start + 0.02);
      gain.gain.setValueAtTime(0.18, end - 0.04);
      gain.gain.linearRampToValueAtTime(0, end);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(start);
      osc.stop(end);
    }
    burstTimer = setTimeout(burst, 1_400);
  };

  burst();

  return {
    stop(): void {
      alive = false;
      if (burstTimer !== null) {
        clearTimeout(burstTimer);
        burstTimer = null;
      }
      void ctx.close();
    },
  };
}

const title = (props.payload.title || props.synthesis || 'Timer').toString();
const totalSeconds = Number(props.payload.duration_seconds) || 0;
const startedAtMs = parseAnchor(props.createdAt);
const anchorWallClock = parseDate(props.createdAt);
const isInvalid = totalSeconds <= 0 || startedAtMs == null;

const totalMs = isInvalid ? 0 : totalSeconds * 1_000;
const initialEndsAtMs = isInvalid ? 0 : startedAtMs! + totalMs;

const isStale = !isInvalid && Date.now() - initialEndsAtMs > STALE_RELOAD_GRACE_MS;

type CardState = 'running' | 'paused' | 'done' | 'stopped' | 'stale' | 'error';

function initialCardState(): CardState {
  if (isInvalid) return 'error';
  if (isStale) return 'stale';
  return 'running';
}
const state = ref<CardState>(initialCardState());

const ringOffset = ref<number>(RING_PATH_LENGTH);

const timeHtml = ref<string>('');

const silenced = ref<boolean>(false);

let endsAtMs: number = initialEndsAtMs;

let pausedRemainingMs: number | null = null;

let displayId: ReturnType<typeof setInterval> | null = null;
let alarmId: ReturnType<typeof setTimeout> | null = null;
let alarm: AlarmHandle | null = null;

let autoStopId: ReturnType<typeof setTimeout> | null = null;

function setProgress(p: number): void {
  const clamped = Math.max(0, Math.min(1, p));
  ringOffset.value = RING_PATH_LENGTH * (1 - clamped);
}

function endClock(): string {
  if (anchorWallClock == null || startedAtMs == null) return formatClock(new Date(wallClockNow().getTime() + (endsAtMs - Date.now())), { seconds: true });
  return formatClock(new Date(anchorWallClock.getTime() + (endsAtMs - startedAtMs)), { seconds: true });
}

function update(): void {
  const remainingMs = pausedRemainingMs ?? endsAtMs - Date.now();
  const remainingSeconds = Math.max(0, Math.ceil(remainingMs / 1_000));
  setProgress(Math.min(1, 1 - remainingSeconds / totalSeconds));
  if (remainingMs > 0) {
    timeHtml.value = `<b>${formatDuration(remainingSeconds)}</b> remaining · ends ${endClock()}`;
  }
}

function onExpire(): void {
  alarmId = null;
  if (displayId !== null) {
    clearInterval(displayId);
    displayId = null;
  }
  timeHtml.value = '<b>Done</b>';
  state.value = 'done';
  setProgress(1);
  alarm = startAlarm();
  autoStopId = setTimeout(silenceAlarm, ALARM_AUTO_STOP_MS);
}

function silenceAlarm(): void {
  if (autoStopId !== null) {
    clearTimeout(autoStopId);
    autoStopId = null;
  }
  if (alarm !== null) {
    alarm.stop();
    alarm = null;
  }
  silenced.value = true;
}

function cleanup(): void {
  if (displayId !== null) {
    clearInterval(displayId);
    displayId = null;
  }
  if (alarmId !== null) {
    clearTimeout(alarmId);
    alarmId = null;
  }
  if (autoStopId !== null) {
    clearTimeout(autoStopId);
    autoStopId = null;
  }
  if (alarm !== null) {
    alarm.stop();
    alarm = null;
  }
}

function onPause(): void {
  if (state.value !== 'running') return;
  pausedRemainingMs = Math.max(0, endsAtMs - Date.now());
  if (alarmId !== null) {
    clearTimeout(alarmId);
    alarmId = null;
  }
  if (alarm !== null) {
    alarm.stop();
    alarm = null;
  }
  state.value = 'paused';
  update();
}

function onResume(): void {
  if (state.value !== 'paused' || pausedRemainingMs === null) return;
  endsAtMs = Date.now() + pausedRemainingMs;
  alarmId = setTimeout(onExpire, pausedRemainingMs);
  pausedRemainingMs = null;
  state.value = 'running';
  update();
}

function onStop(): void {
  cleanup();
  state.value = 'stopped';
  timeHtml.value = '<b>Stopped</b>';
  setProgress(0);
}

const isPauseDisabled = computed<boolean>(
  () => state.value !== 'running' && state.value !== 'paused',
);

const isStopDisabled = computed<boolean>(
  () => state.value === 'stopped' || state.value === 'stale' || state.value === 'error',
);

onMounted((): void => {
  if (isInvalid || isStale) {
    if (isStale) {
      timeHtml.value = '<b>Ended</b>';
      setProgress(1);
    }
    return;
  }

  const remainingMs = endsAtMs - Date.now();
  if (remainingMs <= 0) {
    onExpire();
  } else {
    alarmId = setTimeout(onExpire, remainingMs);
    update();
    displayId = setInterval(update, 1_000);
  }
});

onBeforeUnmount((): void => {
  cleanup();
});
</script>

<template>
  <div v-if="state === 'error'" class="rich-card timer-card timer-card--error">
    Invalid timer payload
  </div>

  <div
    v-else
    class="rich-card timer-card"
    :class="{
      'timer-card--done': state === 'done' || state === 'stale',
      'timer-card--stopped': state === 'stopped',
      'timer-card--silenced': silenced,
    }"
  >
    <div class="timer-card__ring" aria-hidden="true">
      <svg viewBox="0 0 36 36">
        <circle class="timer-card__ring-track" cx="18" cy="18" r="16" />
        <circle
          class="timer-card__ring-fill"
          cx="18"
          cy="18"
          r="16"
          :pathLength="RING_PATH_LENGTH"
          :stroke-dasharray="RING_PATH_LENGTH"
          :stroke-dashoffset="ringOffset"
        />
      </svg>
    </div>

    <div class="timer-card__info">
      <h4 class="timer-card__title">{{ title }}</h4>
      <!-- eslint-disable-next-line vue/no-v-html -->
      <div class="timer-card__time" v-html="timeHtml" />
    </div>

    <div class="timer-card__actions">
      <button
        type="button"
        class="timer-card__btn"
        :title="state === 'paused' ? 'Resume' : 'Pause'"
        :aria-label="state === 'paused' ? 'Resume' : 'Pause'"
        :disabled="isPauseDisabled"
        @click="state === 'paused' ? onResume() : onPause()"
      >
        <span v-if="state !== 'paused'" class="timer-card__glyph timer-card__glyph--pause" aria-hidden="true" />
        <span v-else class="timer-card__glyph timer-card__glyph--play" aria-hidden="true" />
      </button>

      <button
        type="button"
        class="timer-card__btn"
        title="Stop"
        aria-label="Stop"
        :disabled="isStopDisabled"
        @click="onStop"
      >
        <span class="timer-card__glyph timer-card__glyph--stop" aria-hidden="true" />
      </button>
    </div>
  </div>
</template>

<style scoped lang="scss">

.rich-card.timer-card {
  display: grid;
  grid-template-columns: 56px 1fr auto;
  gap: 16px;
  align-items: center;
}

.timer-card__ring {
  position: relative;
  width: 56px;
  height: 56px;

  svg {
    width: 100%;
    height: 100%;
    transform: rotate(-90deg);
  }
}

.timer-card__ring-track {
  fill: none;
  stroke: var(--cell);
  stroke-width: 3;
}

.timer-card__ring-fill {
  fill: none;
  stroke: var(--pink-text);
  stroke-width: 3;
}

.timer-card--done .timer-card__ring-fill {
  stroke: var(--ask-text);
  animation: working 1.4s ease-in-out infinite;
}

.timer-card--done.timer-card--silenced .timer-card__ring-fill {
  animation: none;
}

.timer-card__info {
  min-width: 0;
}

.timer-card__title {
  font-size: var(--fs-title);
  font-weight: 500;
  letter-spacing: -0.005em;
  margin: 0 0 2px;
  color: var(--text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.timer-card__time {
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  font-variant-numeric: tabular-nums;
  color: var(--muted);
  letter-spacing: 0.04em;

  :deep(b) {
    color: var(--muted);
    font-weight: 500;
  }
}

.timer-card__actions {
  display: flex;
  gap: 6px;
}

.timer-card__btn {
  width: var(--control-h);
  height: var(--control-h);
  background: var(--surface-2);
  color: var(--muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  padding: 0;

  &:hover:not(:disabled) {
    color: var(--text);
    background: var(--cell);
  }

  &:active:not(:disabled) {
    translate: 0 1px;
  }

  &:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

}

.timer-card__glyph {
  display: block;
  inline-size: var(--icon);
  block-size: var(--icon);
  background: currentColor;
}

.timer-card__glyph--pause {
  clip-path: polygon(17% 12%, 42% 12%, 42% 88%, 17% 88%, 17% 12%, 58% 12%, 58% 88%, 83% 88%, 83% 12%, 58% 12%);
}

.timer-card__glyph--play {
  clip-path: polygon(25% 10%, 85% 50%, 25% 90%);
}

.timer-card__glyph--stop {
  clip-path: inset(12% round 2px);
}

.timer-card--stopped .timer-card__title {
  color: var(--muted);
}

.timer-card--error {
  display: block;
  color: var(--muted);
  font-style: italic;
}
</style>
