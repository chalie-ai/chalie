<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { ConfigType, describeCron } from '@chalie/shared';
import { useSessionStore } from '../../stores/session';
import type { SchedulerTurn } from '../../api/scheduler';
import { scheduler } from '../../api/scheduler';
import { threadPhase } from '../../utils/threadActivity';
import SideDrawer from './SideDrawer.vue';

const POLL_INTERVAL_MS = 60_000;

const session = useSessionStore();

const turns = ref<SchedulerTurn[]>([]);
let pollTimer: ReturnType<typeof setInterval> | null = null;

const activityTick = ref(0);
function bumpActivity(): void {
  activityTick.value++;
}
function phase(turn: SchedulerTurn): 'working' | 'done' | null {
  void activityTick.value;
  return threadPhase(turn.thread_id, ConfigType.SCHEDULED);
}

async function loadTurns(): Promise<void> {
  try {
    turns.value = await scheduler.turns();
    // eslint-disable-next-line no-empty
  } catch {
  }
}

function startPolling(): void {
  void loadTurns();
  pollTimer = setInterval(() => {
    void loadTurns();
  }, POLL_INTERVAL_MS);
}

function stopPolling(): void {
  if (pollTimer !== null) {
    clearInterval(pollTimer);
    pollTimer = null;
  }
}

watch(
  () => session.schedulerDockOpen,
  (open) => {
    if (open) startPolling();
    else stopPolling();
  },
);

onMounted(() => {
  document.addEventListener('turn-state-changed', bumpActivity);
});
onBeforeUnmount(() => {
  document.removeEventListener('turn-state-changed', bumpActivity);
  stopPolling();
});

function openTurn(turn: SchedulerTurn): void {
  session.openThreadPanel(turn.thread_id, ConfigType.SCHEDULED);
  session.closeSchedulerDock();
}

function cadence(turn: SchedulerTurn): string {
  return describeCron(turn.minute, turn.hour, turn.day, turn.month, turn.weekday);
}
</script>

<template>
  <SideDrawer
    :open="session.schedulerDockOpen"
    title="Schedules"
    @close="session.closeSchedulerDock()"
  >
    <p v-if="!turns.length" class="drawer-empty">No active schedules.</p>

    <button
      v-for="turn in turns"
      :key="turn.thread_id"
      class="drawer-row"
      @click="openTurn(turn)"
    >
      <span class="drawer-row__top">
        <span class="drawer-row__label">{{ turn.gist || turn.preview }}</span>
        <span
          v-if="phase(turn)"
          class="thread-activity-dot"
          :class="phase(turn) ?? ''"
          :title="phase(turn) === 'working' ? 'Working' : 'Unread'"
          aria-hidden="true"
        />
      </span>
      <span class="drawer-row__sub">{{ cadence(turn) }}</span>
    </button>
  </SideDrawer>
</template>
