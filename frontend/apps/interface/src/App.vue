<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted } from 'vue';
import { redirectToLogin, useTheme } from '@chalie/shared';
import { useSessionStore } from './stores/session';
import { useDraftsStore } from './stores/drafts';
import { useVoiceStore } from './stores/voice';
import { useBrowserStore } from './stores/browser';
import { useThreadSidebarStore } from './stores/threadSidebar';
import { useHeartbeat } from './composables/useHeartbeat';
import PresenceBar from './components/layout/PresenceBar.vue';
import ConversationFeed from './components/conversation/ConversationFeed.vue';
import ThreadPanel from './components/conversation/ThreadPanel.vue';
import BrowserPanel from './components/browser/BrowserPanel.vue';
import SearchOverlay from './components/overlays/SearchOverlay.vue';
import QuoteSelection from './components/conversation/QuoteSelection.vue';
import InputDock from './components/layout/InputDock.vue';
import LoadingOverlay from './components/layout/LoadingOverlay.vue';
import AgentsDrawer from './components/overlays/AgentsDrawer.vue';
import SchedulerDock from './components/overlays/SchedulerDock.vue';
import ArtifactsGallery from './components/overlays/ArtifactsGallery.vue';
import ArtifactPreview from './components/overlays/ArtifactPreview.vue';

const { init: initTheme } = useTheme();
const session = useSessionStore();
const voiceStore = useVoiceStore();
const browser = useBrowserStore();
const sidebar = useThreadSidebarStore();
const drafts = useDraftsStore();

const baseDimmed = computed(() => browser.open);

function onSearchHotkey(e: KeyboardEvent): void {
  if (e.key === 'k' && (e.metaKey || e.ctrlKey)) {
    e.preventDefault();
    session.openSearch();
  }
}

function onBeforeUnload(e: BeforeUnloadEvent): void {
  if (drafts.holdsFiles) {
    e.preventDefault();
    e.returnValue = '';
  }
}

let _authRedirected = false;
function handleAuthFailure(): void {
  if (_authRedirected) return;
  _authRedirected = true;
  redirectToLogin();
}

onMounted(() => {
  sidebar.syncViewport();
  window.addEventListener('resize', sidebar.syncViewport, { passive: true });

  initTheme();

  session.onAuthFailure(handleAuthFailure);
  session.init();
  voiceStore.checkAvailability();

  const heartbeat = useHeartbeat();
  heartbeat.onAuthFailure(handleAuthFailure);
  heartbeat.start();

  globalThis.addEventListener('keydown', onSearchHotkey);
  globalThis.addEventListener('beforeunload', onBeforeUnload);
});

onBeforeUnmount(() => {
  globalThis.removeEventListener('keydown', onSearchHotkey);
  globalThis.removeEventListener('beforeunload', onBeforeUnload);
  useHeartbeat().stop();
});
</script>

<template>
  <PresenceBar />

  <LoadingOverlay />

  <div
    v-if="sidebar.overlay"
    class="thread-sidebar__scrim"
    aria-hidden="true"
    @click="sidebar.closeOverlay()"
  ></div>

  <ConversationFeed v-show="sidebar.visible" :class="{ 'weave-dimmed': baseDimmed }" />
  <InputDock v-show="!session.threadOpen" dock-id="main_spine_dock" :class="{ 'weave-dimmed': baseDimmed }" />

  <ThreadPanel :class="{ 'weave-dimmed': baseDimmed }" />

  <ThreadPanel mode="delegate" />

  <BrowserPanel />
  <ArtifactPreview />

  <SearchOverlay />
  <QuoteSelection />

  <div id="overlayRoot"></div>

  <AgentsDrawer />
  <SchedulerDock />
  <ArtifactsGallery />
</template>
