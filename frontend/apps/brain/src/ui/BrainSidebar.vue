<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { ChalieMark, useTheme } from '@chalie/shared';
import { useAccountStore } from '../stores/account';
import { useShellStore } from '../stores/shell';
import { NAV, isItemVisible, visibleSubs, type NavItem, type SubItem } from './nav';

const shell = useShellStore();
const accounts = useAccountStore();
const route = useRoute();
const router = useRouter();
const { theme, toggle: toggleTheme } = useTheme();

const NAV_GROUPS: { title: string; group: NavItem['group'] }[] = [
  { title: 'Cognition', group: 'cognition' },
  { title: 'System', group: 'system' },
  { title: 'YOU', group: 'you' },
];
const navGroups = computed(() =>
  NAV_GROUPS.map((g) => ({
    ...g,
    items: NAV.filter((n) => n.group === g.group && isItemVisible(n, accounts.isMaster)),
  })),
);

function subsOf(item: NavItem): SubItem[] {
  return visibleSubs(item, accounts.isMaster);
}

const activeSection = computed(() => route.path.split('/')[1] || 'providers');
const activeSub = computed(() => route.path.split('/')[2] || '');

function navigate(section: string, sub: string | null = null): void {
  if (shell.providersOnly && section !== 'providers') return;
  router.push({ path: sub ? `/${section}/${sub}` : `/${section}` });
  if (window.innerWidth <= 900) shell.closeMobileSidebar();
}

function isActive(item: NavItem): boolean {
  return activeSection.value === item.id;
}

function isSubActive(item: NavItem, sub: SubItem): boolean {
  return isActive(item) && activeSub.value === sub.id;
}

function isExpanded(item: NavItem): boolean {
  return isActive(item) && !!item.sub && !shell.sidebarCollapsed;
}
</script>

<template>
  <aside class="sidebar">
    <a class="sidebar-brand" href="/">
      <ChalieMark :size="28" />
      <div class="sidebar-brand-text">
        <div class="wordmark">Chalie</div>
        <div class="wordmark-sub">Brain</div>
      </div>
    </a>

    <nav class="sidebar-scroll">
      <div v-if="shell.providersOnly && !shell.sidebarCollapsed" class="sidebar-lock-banner">
        <span class="sidebar-lock-icon"><Icon name="layout-grid" :size="16" /></span>
        <span>Add a provider to unlock the full dashboard.</span>
      </div>

      <div v-for="g in navGroups" :key="g.group" class="nav-group">
        <div v-if="!shell.sidebarCollapsed" class="nav-group-title">{{ g.title }}</div>
        <template v-for="item in g.items" :key="item.id">
          <div :data-section="item.id">
            <button
              :class="['nav-item', { active: isActive(item) }]"
              :data-nav="item.id"
              :data-expanded="isExpanded(item)"
              @click="navigate(item.id, subsOf(item)[0]?.id ?? null)"
            >
              <span class="nav-icon"><Icon :name="item.icon" :size="16" /></span>
              <span class="nav-label">{{ item.label }}</span>
              <span v-if="subsOf(item).length" class="nav-chev"><Icon name="chevron-right" :size="16" /></span>
            </button>
            <div v-if="subsOf(item).length" class="nav-sublist" :data-open="isExpanded(item)">
              <div>
                <button
                  v-for="sub in subsOf(item)"
                  :key="sub.id"
                  :class="['nav-sub', { active: isSubActive(item, sub) }]"
                  :data-sub="sub.id"
                  @click="navigate(item.id, sub.id)"
                >
                  <span>{{ sub.label }}</span>
                </button>
              </div>
            </div>
          </div>
        </template>
      </div>
    </nav>

    <div class="sidebar-footer">
      <button
        type="button"
        class="icon-btn theme-toggle"
        aria-label="Toggle theme"
        @click="toggleTheme"
      >
        <Icon :name="theme === 'dark' ? 'sun' : 'moon'" :size="16" />
      </button>
    </div>
  </aside>
</template>
