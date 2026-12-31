<script setup lang="ts">
import { computed, nextTick } from 'vue';
import { Icon } from '@chalie/shared';
import type { IconName } from '@chalie/shared';
import type { PlanTask } from '../../api/conversation';
import { keepMenuOnScreen } from '../../utils/keepMenuOnScreen';
import { useMenu } from '../../composables/useMenu';

const props = defineProps<{ tasks: PlanTask[] }>();

const STATUS_TEXT: Record<PlanTask['status'], string> = {
  todo: 'to do',
  in_progress: 'in progress',
  done: 'done',
  cancelled: 'cancelled',
};

const MARK: Record<PlanTask['status'], IconName> = {
  todo: 'circle-dashed',
  in_progress: 'loader-circle',
  done: 'circle-check',
  cancelled: 'circle-slash',
};

const { wrapRef, triggerRef, menuRef, menuOpen, onMenuKeydown } = useMenu();

const percent = computed<number>(() => {
  const total = props.tasks.length;
  if (total === 0) return 0;
  const finished = props.tasks.filter((t) => t.status === 'done' || t.status === 'cancelled').length;
  return Math.round((finished / total) * 100);
});

const tone = computed<string>(
  () => `color-mix(in srgb, var(--project-green) ${percent.value}%, var(--project-blue))`,
);

async function toggleMenu(): Promise<void> {
  menuOpen.value = !menuOpen.value;
  await nextTick();
  keepMenuOnScreen(menuRef.value);
  menuRef.value?.focus();
}
</script>

<template>
  <div ref="wrapRef" class="plan-pill">
    <button
      ref="triggerRef"
      type="button"
      class="plan-pill__chip project-tone"
      :style="{ '--tone': tone }"
      :aria-label="`Plan, ${percent}% done`"
      aria-haspopup="menu"
      :aria-expanded="menuOpen"
      @click.stop="toggleMenu"
    >
      <Icon name="list-checks" :size="13" />
      <span class="plan-pill__pct">{{ percent }}%</span>
    </button>

    <div
      v-if="menuOpen"
      ref="menuRef"
      class="menu-panel plan-pill__menu"
      role="menu"
      aria-label="Plan"
      tabindex="-1"
      @keydown.esc="onMenuKeydown"
    >
      <div
        v-for="t in tasks"
        :key="t.number"
        role="menuitem"
        class="menu-item plan-pill__step"
        :class="`plan-pill__step--${t.status}`"
      >
        <span class="plan-pill__mark" aria-hidden="true">
          <Icon :name="MARK[t.status]" :size="13" :class="{ 'plan-pill__spin': t.status === 'in_progress' }" />
        </span>
        <span class="plan-pill__title">{{ t.title }}</span>
        <span class="plan-pill__status">, {{ STATUS_TEXT[t.status] }}</span>
      </div>
    </div>
  </div>
</template>

<style scoped lang="scss">
.plan-pill {
  position: relative;
  flex-shrink: 0;
  min-width: 0;
}

.plan-pill__chip {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 2px var(--space-sm);
  border-radius: var(--radius);
  font: 500 var(--fs-mono) var(--font-ui);
  cursor: pointer;
}

.plan-pill__chip:hover {
  filter: brightness(0.96);
}

.plan-pill__pct {
  font-variant-numeric: tabular-nums;
}

.plan-pill__menu {
  position: absolute;
  top: 100%;
  left: 0;
  z-index: 200;
  margin-top: 6px;
  min-width: 200px;
  max-width: min(320px, calc(100vw - 2 * var(--space-md)));
  max-height: 60vh;
  overflow-y: auto;
  outline: none;
}

.plan-pill__step {
  font-size: var(--fs-mono);
}

.plan-pill__step--done,
.plan-pill__step--cancelled {
  color: var(--muted);
}

.plan-pill__step--cancelled .plan-pill__title {
  text-decoration: line-through;
}

.plan-pill__mark {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 13px;
  height: 13px;
  flex-shrink: 0;
}

.plan-pill__step--todo .plan-pill__mark,
.plan-pill__step--cancelled .plan-pill__mark {
  color: var(--muted);
}

.plan-pill__step--in_progress .plan-pill__mark {
  color: var(--pink-text);
}

.plan-pill__step--done .plan-pill__mark {
  color: var(--allow-text);
}

.plan-pill__spin {
  animation: plan-pill-spin 1s linear infinite;
}

.plan-pill__title {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}

.plan-pill__status {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
}

@media (max-width: 480px) {
  .plan-pill__chip {
    gap: 4px;
    padding: 2px var(--space-xs);
  }

  .plan-pill__menu {
    min-width: 0;
  }
}

@keyframes plan-pill-spin {
  to { transform: rotate(360deg); }
}
</style>
