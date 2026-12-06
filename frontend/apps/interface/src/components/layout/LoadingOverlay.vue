<script setup lang="ts">
/**
 * Loading overlay — the "Waking up Chalie..." splash shown while the backend is
 * still starting.
 *
 * Poll GET /ready every 2s, up to 120s. The splash shows only once a poll says
 * not ready, so a backend that is already up never shows it, and it goes the
 * moment { ready: true } arrives. Skip stops the poll and dismisses; on timeout
 * it dismisses anyway so the UI is never permanently blocked.
 *
 * Voice availability is a SEPARATE concern (voiceStore) and must NOT gate this
 * overlay — a slow/unavailable voice service can never block first paint.
 */
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { system } from '../../api/system';

const POLL_INTERVAL_MS = 2000;
const MAX_WAIT_MS = 120_000;

const visible = ref(false);

/** Cleared to stop the poll loop (skip click or unmount). */
let pollActive = true;

function skip(): void {
  pollActive = false;
  visible.value = false;
}

/** readyCheck never rejects, so no try/catch is needed. */
async function pollUntilReady(): Promise<void> {
  const deadline = Date.now() + MAX_WAIT_MS;
  while (pollActive && Date.now() < deadline) {
    const result = await system.readyCheck();
    if (!pollActive) return; // skip clicked during the await
    if (result.ready) break;
    visible.value = true;
    await new Promise((resolve) => setTimeout(resolve, POLL_INTERVAL_MS));
  }
  // Ready, timed out or skipped — the UI is never blocked.
  visible.value = false;
}

onMounted(() => {
  void pollUntilReady();
});

onBeforeUnmount(() => {
  pollActive = false;
});
</script>

<template>
  <output v-if="visible" id="loadingOverlay" class="loading-overlay" aria-live="polite">
    <div class="loading-overlay__content">
      <div class="loading-overlay__dot" aria-hidden="true"></div>
      <p class="loading-overlay__text">Waking up Chalie...</p>
      <button class="loading-overlay__skip" aria-label="Skip loading" @click="skip">skip</button>
    </div>
  </output>
</template>
