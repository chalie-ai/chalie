<script setup lang="ts">
/**
 * Activity drawer — a slide-out panel listing, under the title "Agents", every
 * subagent still running or waiting for a reply, oldest first, from the agents
 * store.
 *
 * A row is its type's icon and the one-line summary of the call that started
 * it — the type's name when the call has none, never the tool name or number —
 * then the pulsing dot while it runs, or the word "waiting" while it waits for
 * a reply; it opens its transcript under that title.
 *
 * The trigger button lives in PresenceBar.vue and shows only while the list has
 * rows; the drawer shell (scrim, panel, close, show/hide) is SideDrawer. The
 * hint appears on the first open with rows, and the panel closes itself when
 * the last row clears.
 */
import { computed, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import type { DelegateRef } from '@chalie/shared';
import { webPlatformAdapter } from '@chalie/shared';
import { useSessionStore } from '../../stores/session';
import { useAgentsStore } from '../../stores/agents';
import { subagentKind } from '../../utils/delegateChannel';
import SideDrawer from './SideDrawer.vue';

const HINT_KEY = 'task_strip_hint_shown';

const session = useSessionStore();
const agents = useAgentsStore();
const { isOpen } = storeToRefs(agents);

const rows = computed(() =>
  agents.active.map((agent) => {
    const kind = subagentKind(agent.type);
    return {
      delegate: { channel: agent.channel, turn_id: agent.turn_id },
      key: agent.agent_id,
      icon: kind.icon,
      title: agent.summary.trim() || kind.name,
      waiting: agent.status === 'waiting',
    };
  }),
);

/** Open a subagent's transcript from its row, then close the drawer. */
function openSubagent(delegate: DelegateRef, title: string): void {
  session.openDelegatePanel(delegate, title);
  agents.close();
}

const hintShown = ref(webPlatformAdapter.getItem(HINT_KEY) === '1');

/** Show the first-time hint only when the drawer is open with rows. */
const showHint = computed(() => !hintShown.value && isOpen.value && rows.value.length > 0);

watch(isOpen, (open) => {
  if (open && rows.value.length > 0 && !hintShown.value) {
    hintShown.value = true;
    webPlatformAdapter.setItem(HINT_KEY, '1');
  }
});

watch(
  () => rows.value.length,
  (count) => {
    if (count === 0 && isOpen.value) agents.close();
  },
);
</script>

<template>
  <SideDrawer :open="isOpen" title="Activity" @close="agents.close()">
    <h3 class="agents-drawer__section">Agents</h3>
    <button
      v-for="row in rows"
      :key="row.key"
      type="button"
      class="drawer-row"
      @click="openSubagent(row.delegate, row.title)"
    >
      <span class="drawer-row__top">
        <component :is="row.icon" class="drawer-row__icon" :size="16" aria-hidden="true" />
        <span class="drawer-row__label">{{ row.title }}</span>
        <span v-if="row.waiting" class="agents-drawer__status">waiting</span>
        <span v-else class="thread-activity-dot working" aria-hidden="true" />
      </span>
    </button>

    <div v-if="showHint" class="agents-drawer__hint">I'll show what I'm working on here.</div>
  </SideDrawer>
</template>

<style scoped lang="scss">
// The list's title, small and uppercase like the search overlay's tags.
.agents-drawer__section {
  margin: 0;
  padding: 12px 16px 4px;
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  font-weight: 400;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--muted);
}

// Stands in for the working dot while an agent waits for a reply.
.agents-drawer__status {
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  color: var(--muted);
}

.agents-drawer__hint {
  font-size: var(--fs-body);
  color: var(--muted);
  padding: 8px 16px 4px;
  font-style: italic;
}
</style>
