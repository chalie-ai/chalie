<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted } from 'vue';
import { redirectToLogin, useTheme } from '@chalie/shared';
import { useSessionStore } from './stores/session';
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

const { init: initTheme } = useTheme();
const session = useSessionStore();
const voiceStore = useVoiceStore();
const browser = useBrowserStore();
const sidebar = useThreadSidebarStore();

// When the browser panel is open the base layer (the thread list or the open
// thread, and its dock) dims and blurs behind it. The panel and top bar stay
// crisp.
const baseDimmed = computed(() => browser.open);

// Cmd/Ctrl-K toggles the thread-search overlay; the overlay owns Esc-to-close.
function onSearchHotkey(e: KeyboardEvent): void {
  if (e.key === 'k' && (e.metaKey || e.ctrlKey)) {
    e.preventDefault();
    session.openSearch();
  }
}

// Single auth-failure redirect — wired to BOTH the session store (turn-level
// auth_failed) and the heartbeat (periodic /auth/status).
let _authRedirected = false;
function handleAuthFailure(): void {
  if (_authRedirected) return;
  _authRedirected = true;
  redirectToLogin();
}

onMounted(() => {
  // The thread sidebar docks beside an open thread on a wide screen and overlays
  // it below the breakpoint, so the viewport width is part of the page's layout.
  sidebar.syncViewport();
  window.addEventListener('resize', sidebar.syncViewport, { passive: true });

  // Theme first, then session (WS connect). Voice availability runs independently —
  // it only governs mic/speaker visibility and must never gate the loading overlay.
  initTheme();

  session.onAuthFailure(handleAuthFailure);
  session.init();
  voiceStore.checkAvailability();

  // Heartbeat also surfaces auth expiry via /auth/status.
  const heartbeat = useHeartbeat();
  heartbeat.onAuthFailure(handleAuthFailure);
  heartbeat.start();
  // Prime geolocation permission once after start.
  void heartbeat.requestLocationPermission();

  globalThis.addEventListener('keydown', onSearchHotkey);
});

onBeforeUnmount(() => {
  globalThis.removeEventListener('keydown', onSearchHotkey);
  useHeartbeat().stop();
});
</script>

<template>
  <PresenceBar />

  <LoadingOverlay />

  <!-- The thread list, and below it the composer that starts a new thread. The
       dock steps aside while a thread is open — hidden, not unmounted, so it
       keeps its draft and voice recorder; the list stays on the page as the
       sidebar instead. The dock is the same component as a thread's own; only
       the turn_id differs (null here scaffolds a new thread). Multiple docks
       share global stores, so the focus-routed handlers (voice/interrupt/attach
       strip) target the active dock only — see InputDock. -->
  <!-- The list is one instance, mounted always: the whole page with no thread
       open, and while a thread is open a sidebar on its left — docked, or an
       overlay under a scrim below the breakpoint. Which of those, and whether
       it is showing at all, is the sidebar store's (stores/threadSidebar.ts);
       the classes it puts on the list are laid out in styles/interface.scss. -->
  <div
    v-if="sidebar.overlay"
    class="thread-sidebar__scrim"
    aria-hidden="true"
    @click="sidebar.closeOverlay()"
  ></div>

  <ConversationFeed v-show="sidebar.visible" :class="{ 'weave-dimmed': baseDimmed }" />
  <InputDock v-show="!session.threadOpen" dock-id="main_spine_dock" :class="{ 'weave-dimmed': baseDimmed }" />

  <!-- The open thread, in place of the list — a row on the list (or an ask,
       a search hit, a schedule) opens it; it carries its own reply dock. -->
  <ThreadPanel :class="{ 'weave-dimmed': baseDimmed }" />

  <!-- A subagent's transcript: the same panel, in its pop-out mode, on top of
       whatever is open. The thread that spawned it stays open and visible
       underneath; opened from the Activity drawer on the home list, the list
       is what stays under it. Like the thread instance, it renders nothing
       until the store has a subagent open. -->
  <ThreadPanel mode="delegate" />

  <!-- Slide-over browser panel — the top-bar browser button opens it, and so
       does Chalie handing a tab to the user; it sits above a thread panel. -->
  <BrowserPanel />

  <!-- Thread search overlay — Cmd/Ctrl-K or the top-bar search button. -->
  <SearchOverlay />
  <QuoteSelection />

  <!-- Teleport target for dialogs -->
  <div id="overlayRoot"></div>

  <!-- AgentsDrawer and SchedulerDock self-render and self-subscribe to their
       stores and bus events. -->
  <AgentsDrawer />
  <SchedulerDock />
</template>
