<script setup lang="ts">
import { computed } from 'vue';
import { AskRow, useAsksStore, useWaitClock } from '@chalie/shared';
import { useSessionStore } from '../../stores/session';
import { useBrowserStore } from '../../stores/browser';

const session = useSessionStore();
const asks = useAsksStore();
const browser = useBrowserStore();
const browserAway = computed(() =>
  browser.awayFrom({ turnId: session.panelThreadId, type: session.panelType }),
);

const now = useWaitClock(() => asks.offScreen.length + browserAway.value.length);
</script>

<template>
  <div class="offscreen-asks" aria-live="polite">
    <AskRow
      v-for="ask in session.historyLoading ? [] : asks.offScreen"
      :key="ask.ask_id"
      :ask="ask"
      :now="now"
    />
    <AskRow
      v-for="ask in session.historyLoading ? [] : browserAway"
      :key="ask.ask_id"
      :ask="ask"
      :now="now"
      @open="browser.openPanel(ask.data.tab_id)"
    />
  </div>
</template>
