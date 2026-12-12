<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import type { DelegateRef } from '@chalie/shared';
import { webPlatformAdapter } from '@chalie/shared';
import { useSessionStore } from '../../stores/session';
import { useAgentsStore } from '../../stores/agents';
import type { AgentPlan } from '../../api/agents';
import { subagentKind } from '../../utils/delegateChannel';
import SideDrawer from './SideDrawer.vue';
import ProgressRing from '../shared/ProgressRing.vue';

const HINT_KEY = 'task_strip_hint_shown';

const session = useSessionStore();
const agents = useAgentsStore();
const { isOpen } = storeToRefs(agents);

function planRing(plan: AgentPlan | null | undefined): { percent: number; color: string } | null {
  if (!plan || plan.total <= 0) return null;
  const percent = Math.round((plan.done / plan.total) * 100);
  return {
    percent,
    color: `color-mix(in srgb, var(--project-green) ${percent}%, var(--project-blue))`,
  };
}

const rows = computed(() =>
  agents.active.map((agent) => {
    const kind = subagentKind(agent.type);
    return {
      delegate: { channel: agent.channel, thread_id: agent.thread_id },
      key: agent.agent_id,
      icon: kind.icon,
      title: agent.summary.trim() || kind.name,
      plan: planRing(agent.plan),
    };
  }),
);

function openSubagent(delegate: DelegateRef, title: string): void {
  session.openDelegatePanel(delegate, title);
  agents.close();
}

const hintShown = ref(webPlatformAdapter.getItem(HINT_KEY) === '1');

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
        <Icon :name="row.icon" class="drawer-row__icon" :size="16" />
        <span class="drawer-row__label">{{ row.title }}</span>
        <span
          v-if="row.plan"
          class="agents-drawer__plan"
          role="img"
          :aria-label="`Plan, ${row.plan.percent}% done`"
        >
          <ProgressRing :percent="row.plan.percent" :color="row.plan.color" />
        </span>
        <span v-else class="thread-activity-dot working" aria-hidden="true" />
      </span>
    </button>

    <div v-if="showHint" class="agents-drawer__hint">I'll show what I'm working on here.</div>
  </SideDrawer>
</template>

<style scoped lang="scss">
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

.agents-drawer__plan {
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
}

.agents-drawer__hint {
  font-size: var(--fs-body);
  color: var(--muted);
  padding: 8px 16px 4px;
  font-style: italic;
}
</style>
