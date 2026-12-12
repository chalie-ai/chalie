<script setup lang="ts">
import { computed } from 'vue';
import { AskRow, useAsksStore, useWaitClock, type InlineAsk } from '@chalie/shared';
import { useSessionStore } from '../../stores/session';
import { useBrowserStore } from '../../stores/browser';

const session = useSessionStore();
const asks = useAsksStore();
const browser = useBrowserStore();
const browserAway = computed(() =>
  browser.awayFrom({ turnId: session.panelThreadId, type: session.panelType }),
);

const now = useWaitClock(() => asks.offScreen.length + browserAway.value.length);

function openTurn(ask: InlineAsk): void {
  if (ask.data.origin) session.openThreadPanel(ask.data.origin.thread_id, ask.data.origin.type);
}
</script>

<template>
  <div class="offscreen-asks" aria-live="polite">
    <AskRow
      v-for="ask in session.historyLoading ? [] : asks.offScreen"
      :key="ask.ask_id"
      :ask="ask"
      :now="now"
      @open="openTurn(ask)"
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
