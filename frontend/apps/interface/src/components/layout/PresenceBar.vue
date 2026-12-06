<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { Bot, Brain, CalendarClock, Globe, Moon, Search, Sun } from '@lucide/vue';
import { useSessionStore } from '../../stores/session';
import { useBrowserStore } from '../../stores/browser';
import { useAgentsStore } from '../../stores/agents';
import { ChalieMark, ConfigType, webPlatformAdapter, useTheme } from '@chalie/shared';
import { emit } from '../../composables/useEventBus';
import { hasDoneScheduled, isAnyTurnWorking } from '../../utils/turnDom';

// Scheduler-dock activity cue: pink icon when any scheduled turn is
// "done" (settled unseen). Mirrors SchedulerDock.vue's bumpActivity pattern.
const hasSchedulerActivity = ref(hasDoneScheduled());
// The mark's dot pulses while any thread has work in flight.
const isSending = ref(isAnyTurnWorking(ConfigType.USER));

// A turn's working state changes on a WS frame ('turn-state-changed') and on
// a render that stamps it from the fetched block ('turn-upserted').
function onTurnStateChanged(): void {
  hasSchedulerActivity.value = hasDoneScheduled();
  isSending.value = isAnyTurnWorking(ConfigType.USER);
}
const session = useSessionStore();

const browser = useBrowserStore();
const agents = useAgentsStore();

function toggleBrowser(): void {
  if (browser.open) browser.closePanel();
  else browser.openPanel();
}

const { toggle, theme } = useTheme();

function handleThemeToggle(): void {
  toggle();
  emit('chalie:theme-changed', { theme: theme.value });
}

/** Settings button → open the Brain admin dashboard via the platform adapter. */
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
    <!-- The mark is the way back to the full list: it closes the open thread,
         and the sidebar store takes the overlay down with it (its watcher on
         `session.threadOpen`), so nothing here calls the sidebar store. -->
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
        <Search :size="16" aria-hidden="true" />
      </button>
      <button
        id="schedulerDockBtn"
        class="btn-icon"
        :class="{ 'has-activity': hasSchedulerActivity }"
        aria-label="Schedules"
        title="Schedules"
        @click="session.openSchedulerDock()"
      >
        <CalendarClock :size="16" aria-hidden="true" />
      </button>
      <button
        v-if="agents.active.length > 0"
        id="taskDrawerBtn"
        class="btn-icon has-activity"
        aria-label="Activity"
        title="Activity"
        @click="agents.open()"
      >
        <Bot :size="16" aria-hidden="true" />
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
        <Globe :size="16" aria-hidden="true" />
      </button>
      <button id="settingsBtn" class="btn-icon" aria-label="Settings" @click="handleSettings">
        <Brain :size="16" />
      </button>
      <button
        id="themeBtn"
        class="btn-icon"
        aria-label="Toggle light or dark theme"
        title="Toggle light / dark"
        @click="handleThemeToggle"
      >
        <Moon v-if="theme === 'dark'" :size="16" aria-hidden="true" />
        <Sun v-else :size="16" aria-hidden="true" />
      </button>
    </div>
  </header>
</template>

<style scoped lang="scss">
// The mark as a control: a bare button, so the logo keeps its 28px and the bar
// keeps its line. The focus ring is the one every other button in this header
// takes from the shared base stylesheet (afterhours.css `:focus-visible`),
// restated here so the mark shows it too.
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

// Pink cue on a dock button: the scheduler's when any scheduled turn is
// "done" (settled unseen), the Activity button's while it shows (an agent is
// running or waiting), the browser's while a tab waits for the user. The
// icon SVG inherits this via currentColor, so setting it on the button
// cascades to the icon.
.has-activity {
  color: var(--pink-text);
}
</style>
