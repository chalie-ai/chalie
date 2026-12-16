<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { useSessionStore } from '../../stores/session';
import { useBrowserStore } from '../../stores/browser';
import { useAgentsStore } from '../../stores/agents';
import { useArtifactsStore } from '../../stores/artifacts';
import { useAccountStore } from '@chalie/shared';
import { AccountMenu, ChalieMark, ConfigType, webPlatformAdapter, useTheme } from '@chalie/shared';
import { emit } from '../../composables/useEventBus';
import { hasDoneScheduled, isAnyTurnWorking } from '../../utils/turnDom';

const hasSchedulerActivity = ref(hasDoneScheduled());
const isSending = ref(isAnyTurnWorking(ConfigType.USER));

function onTurnStateChanged(): void {
  hasSchedulerActivity.value = hasDoneScheduled();
  isSending.value = isAnyTurnWorking(ConfigType.USER);
}
const session = useSessionStore();

const browser = useBrowserStore();
const agents = useAgentsStore();
const artifacts = useArtifactsStore();
const auth = useAccountStore();

function toggleBrowser(): void {
  if (browser.open) browser.closePanel();
  else browser.openPanel();
}

const { toggle, theme } = useTheme();

function handleThemeToggle(): void {
  toggle();
  emit('chalie:theme-changed', { theme: theme.value });
}

function handleSettings(): void {
  webPlatformAdapter.openBrain();
}

onMounted(() => {
  document.addEventListener('turn-state-changed', onTurnStateChanged);
  document.addEventListener('turn-upserted', onTurnStateChanged);
});
onBeforeUnmount(() => {
  document.removeEventListener('turn-state-changed', onTurnStateChanged);
  document.removeEventListener('turn-upserted', onTurnStateChanged);
});
</script>

<template>
  <header class="presence-bar">
    <button
      type="button"
      class="presence-bar__home"
      aria-label="All threads"
      title="Show all threads"
      @click="session.closeThreadPanel()"
    >
      <ChalieMark :size="28" :working="isSending" />
    </button>
    <div class="presence-bar__right">
      <button
        id="searchBtn"
        class="btn-icon"
        aria-label="Search threads"
        title="Search threads (⌘K)"
        @click="session.openSearch()"
      >
        <Icon name="search" :size="16" />
      </button>
      <button
        id="schedulerDockBtn"
        class="btn-icon"
        :class="{ 'has-activity': hasSchedulerActivity }"
        aria-label="Schedules"
        title="Schedules"
        @click="session.openSchedulerDock()"
      >
        <Icon name="calendar-clock" :size="16" />
      </button>
      <button
        id="artifactsBtn"
        class="btn-icon"
        :aria-expanded="artifacts.galleryOpen"
        aria-label="Artifacts"
        title="Artifacts"
        @click="artifacts.toggleGallery()"
      >
        <Icon name="file-code" :size="16" />
      </button>
      <button
        v-if="agents.active.length > 0"
        id="taskDrawerBtn"
        class="btn-icon has-activity"
        aria-label="Activity"
        title="Activity"
        @click="agents.open()"
      >
        <Icon name="bot" :size="16" />
      </button>
      <button
        id="browserBtn"
        class="btn-icon"
        :class="{ 'has-activity': browser.waiting }"
        :aria-expanded="browser.open"
        :aria-label="browser.waiting ? 'Browser, a tab is waiting for you' : 'Browser'"
        title="Browser"
        @click="toggleBrowser"
      >
        <Icon name="globe" :size="16" />
      </button>
      <button id="settingsBtn" class="btn-icon" aria-label="Settings" @click="handleSettings">
        <Icon name="brain" :size="16" />
      </button>
      <button
        id="themeBtn"
        class="btn-icon"
        aria-label="Toggle light or dark theme"
        title="Toggle light / dark"
        @click="handleThemeToggle"
      >
        <Icon v-if="theme === 'dark'" name="moon" :size="16" />
        <Icon v-else name="sun" :size="16" />
      </button>
      <AccountMenu v-if="auth.account" :account="auth.account" />
    </div>
  </header>
</template>

<style scoped lang="scss">
.presence-bar__home {
  display: inline-flex;
  align-items: center;
  padding: 0;
  border: none;
  background: none;
  cursor: pointer;
}

.presence-bar__home:focus-visible {
  outline: 2px solid var(--text);
  outline-offset: 3px;
}

.has-activity {
  color: var(--pink-text);
}
</style>
