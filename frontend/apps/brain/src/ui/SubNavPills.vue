<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { RouterLink, useRoute } from 'vue-router';
import { NAV, visibleSubs, type SubItem } from './nav';
import { useAccountStore } from '../stores/account';

const props = defineProps<{ section: string }>();

const route = useRoute();
const accounts = useAccountStore();
const nav = ref<HTMLElement | null>(null);

const item = computed(() => NAV.find((n) => n.id === props.section));
const subs = computed<SubItem[]>(() =>
  item.value ? visibleSubs(item.value, accounts.isMaster) : [],
);
const label = computed(() => item.value?.label ?? props.section);

const activeSection = computed(() => route.path.split('/')[1] ?? '');
const activeSub = computed(() => route.path.split('/')[2] ?? '');

function isActive(sub: SubItem): boolean {
  return activeSection.value === props.section && activeSub.value === sub.id;
}

onMounted(() => {
  nav.value
    ?.querySelector<HTMLElement>('.active')
    ?.scrollIntoView({ inline: 'center', block: 'nearest' });
});
</script>

<template>
  <nav v-if="subs.length" ref="nav" class="sub-pill-nav" :aria-label="label">
    <RouterLink
      v-for="sub in subs"
      :key="sub.id"
      class="sub-pill"
      :class="{ active: isActive(sub) }"
      :aria-current="isActive(sub) ? 'page' : undefined"
      :to="`/${props.section}/${sub.id}`"
    >
      {{ sub.label }}
    </RouterLink>
  </nav>
</template>

<style scoped>
.sub-pill-nav {
  display: none;
  align-items: center;
  gap: 10px;
  max-width: 100%;
  margin: 0 0 26px;
  overflow-x: auto;
  flex-wrap: nowrap;
  scrollbar-width: none;
  -webkit-overflow-scrolling: touch;
}

.sub-pill-nav::-webkit-scrollbar {
  display: none;
}

.sub-pill {
  display: inline-flex;
  align-items: center;
  flex: 0 0 auto;
  height: var(--control-h);
  padding: 0 var(--space-md);
  border-radius: 999px;
  background: var(--surface-2);
  color: var(--muted);
  font-size: var(--fs-body);
  text-decoration: none;
  white-space: nowrap;
}

.sub-pill.active {
  background: color-mix(in srgb, var(--pink) 22%, transparent);
  color: var(--text);
}

@media (max-width: 900px) {
  .sub-pill-nav {
    display: flex;
  }
}
</style>
