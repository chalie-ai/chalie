<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed, nextTick, onUpdated, ref, watch } from 'vue';
import { useAsksStore } from '@chalie/shared';
import { useBrowserStore } from '../../stores/browser';
import type { BrowserTab } from '../../api/browser';
import { withScheme, type StreamMeta } from '../../utils/browserInput';
import BrowserView from './BrowserView.vue';
import CertificateWarning from './CertificateWarning.vue';

const browser = useBrowserStore();
const asks = useAsksStore();

const panelRef = ref<HTMLElement | null>(null);
const addressRef = ref<HTMLInputElement | null>(null);
const bodyRef = ref<HTMLElement | null>(null);
const viewRef = ref<InstanceType<typeof BrowserView> | null>(null);
const canGo = ref<{ back: boolean; forward: boolean }>({ back: false, forward: false });
const address = ref('');
const firstAddress = ref('');
const keyboard = ref(false);
let opener: HTMLElement | null = null;
let editingAddress = false;

const tab = computed(() => browser.selectedTab);
const handoff = computed(() => (tab.value ? asks.handoffOn(tab.value.id) : null));

function tabName(t: BrowserTab): string {
  if (t.certificate_error) return 'Certificate warning';
  return t.url === 'about:blank' ? 'New tab' : t.title || t.url;
}

function tabAddress(t: BrowserTab | null): string | undefined {
  return t?.certificate_error?.url ?? t?.url;
}

function shownAddress(url: string | undefined): string {
  return url === 'about:blank' ? '' : (url ?? '');
}

watch(
  () => browser.open,
  async (isOpen) => {
    if (isOpen) {
      opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      resetAddress();
      await nextTick();
      panelRef.value?.focus();
      return;
    }
    if (opener?.isConnected) opener.focus();
    opener = null;
  },
);

watch(
  () => browser.selectedTabId,
  () => {
    if (document.activeElement === addressRef.value) panelRef.value?.focus();
    resetAddress();
    keyboard.value = false;
    canGo.value = { back: false, forward: false };
  },
);

watch(
  () => tab.value?.certificate_error != null,
  () => {
    keyboard.value = false;
  },
);

onUpdated(() => {
  if (browser.open && document.activeElement === document.body) panelRef.value?.focus();
});

watch(
  () => shownAddress(tabAddress(tab.value)),
  (url) => {
    if (!editingAddress) address.value = url;
  },
  { immediate: true },
);

function onMeta(meta: StreamMeta): void {
  canGo.value = { back: meta.can_go_back, forward: meta.can_go_forward };
}

function onAddressFocus(): void {
  editingAddress = true;
  addressRef.value?.select();
}

function resetAddress(): void {
  editingAddress = false;
  address.value = shownAddress(tabAddress(tab.value));
}

function go(): void {
  const current = tab.value;
  const typed = address.value.trim();
  if (!current || !typed) return;
  const url = withScheme(typed);
  viewRef.value?.focusPage();
  address.value = url;
  void browser.navigate(current.id, url);
}

function toggleKeyboard(): void {
  keyboard.value = !keyboard.value;
  viewRef.value?.setKeyboard(keyboard.value);
  if (!keyboard.value) panelRef.value?.focus();
}

async function newTab(): Promise<void> {
  if (!(await browser.createTab())) return;
  await nextTick();
  addressRef.value?.focus();
}

async function openFirst(): Promise<void> {
  const typed = firstAddress.value.trim();
  if (typed && (await browser.createTab(withScheme(typed)))) firstAddress.value = '';
}

function switchFocus(): void {
  if (bodyRef.value?.contains(document.activeElement)) addressRef.value?.focus();
  else viewRef.value?.focusPage();
}

function containTab(e: KeyboardEvent): void {
  const panel = panelRef.value;
  if (!panel) return;
  const controls = [
    ...panel.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled), textarea'),
  ].filter((el) => el.getClientRects().length > 0);
  const first = controls[0];
  const last = controls.at(-1);
  if (!first || !last) return;
  const active = document.activeElement;
  if (e.shiftKey && (active === first || active === panel)) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && active === last) {
    e.preventDefault();
    first.focus();
  }
}

function onKeydown(e: KeyboardEvent): void {
  switch (e.key) {
    case 'Escape':
      e.stopPropagation();
      browser.closePanel();
      return;
    case 'F6':
      e.preventDefault();
      e.stopPropagation();
      switchFocus();
      return;
    case 'Tab':
      containTab(e);
  }
}
</script>

<template>
  <aside
    v-if="browser.open"
    ref="panelRef"
    class="browser-panel"
    role="dialog"
    aria-modal="true"
    aria-label="Browser"
    tabindex="-1"
    @keydown="onKeydown"
  >
    <header class="browser-panel__header">
      <div class="browser-panel__tabs">
        <div
          v-for="t in browser.tabs"
          :key="t.id"
          class="browser-panel__tab"
          :class="{ 'browser-panel__tab--selected': t.id === browser.selectedTabId }"
        >
          <button
            type="button"
            class="browser-panel__tab-name"
            :aria-current="t.id === browser.selectedTabId ? 'true' : undefined"
            :aria-label="asks.handoffOn(t.id) ? `${tabName(t)}, waiting for you` : undefined"
            :title="tabName(t)"
            @click="browser.select(t.id)"
          >
            <span v-if="asks.handoffOn(t.id)" class="browser-panel__tab-mark" aria-hidden="true" />
            <span class="browser-panel__tab-text">{{ tabName(t) }}</span>
          </button>
          <button
            v-if="t.opener === 'user'"
            type="button"
            class="btn-icon btn-icon--small"
            :aria-label="`Close ${tabName(t)}`"
            title="Close tab"
            @click="browser.closeTab(t.id)"
          >
            <Icon name="x" :size="16" />
          </button>
        </div>
        <button type="button" class="btn-icon" aria-label="New tab" title="New tab" @click="newTab">
          <Icon name="plus" :size="16" />
        </button>
      </div>
      <button
        type="button"
        class="btn-icon"
        aria-label="Close browser"
        title="Close browser"
        @click="browser.closePanel()"
      >
        <Icon name="x" :size="16" />
      </button>
    </header>

    <div v-if="tab" class="browser-panel__toolbar">
      <button
        type="button"
        class="btn-icon browser-panel__nav"
        aria-label="Back"
        title="Back"
        :disabled="!canGo.back && !tab.certificate_error"
        @click="browser.goHistory(tab.id, 'back')"
      >
        <Icon name="arrow-left" :size="16" />
      </button>
      <button
        type="button"
        class="btn-icon browser-panel__nav"
        aria-label="Forward"
        title="Forward"
        :disabled="!canGo.forward"
        @click="browser.goHistory(tab.id, 'forward')"
      >
        <Icon name="arrow-right" :size="16" />
      </button>
      <button
        type="button"
        class="btn-icon browser-panel__nav"
        aria-label="Reload"
        title="Reload"
        @click="browser.goHistory(tab.id, 'reload')"
      >
        <Icon name="rotate-cw" :size="16" />
      </button>
      <form class="browser-panel__address" @submit.prevent="go">
        <input
          ref="addressRef"
          v-model="address"
          type="text"
          inputmode="url"
          enterkeyhint="go"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          aria-label="Address"
          placeholder="Enter an address"
          @focus="onAddressFocus"
          @blur="resetAddress"
        />
      </form>
      <button
        type="button"
        class="btn-icon browser-panel__keyboard"
        aria-label="Keyboard"
        title="Keyboard"
        :aria-pressed="keyboard"
        @click="toggleKeyboard"
      >
        <Icon name="keyboard" :size="16" />
      </button>
    </div>

    <div v-if="handoff" class="browser-panel__handoff" role="status">
      <span class="browser-panel__handoff-text">
        Chalie needs you here{{ handoff.data.reason ? `: ${handoff.data.reason}` : '' }}
      </span>
      <button type="button" class="btn btn-primary" @click="asks.reply(handoff.ask_id, null)">
        Done
      </button>
    </div>

    <div ref="bodyRef" class="browser-panel__body">
      <CertificateWarning
        v-if="tab?.certificate_error"
        :refused="tab.certificate_error"
        @proceed="browser.proceed(tab.id)"
        @back="browser.goHistory(tab.id, 'back')"
      />
      <BrowserView v-else-if="tab" ref="viewRef" :key="tab.id" :tab-id="tab.id" @meta="onMeta" />
      <form v-else class="browser-panel__empty" @submit.prevent="openFirst">
        <p class="browser-panel__empty-title">No tabs open</p>
        <div class="browser-panel__empty-row">
          <input
            v-model="firstAddress"
            type="text"
            inputmode="url"
            enterkeyhint="go"
            autocomplete="off"
            autocapitalize="off"
            spellcheck="false"
            aria-label="Address"
            placeholder="Enter an address"
          />
          <button type="submit" class="btn btn-primary" :disabled="!firstAddress.trim()">
            Open
          </button>
        </div>
      </form>
    </div>
  </aside>
</template>

<style scoped lang="scss">
.browser-panel {
  position: fixed;
  top: var(--presence-bar-h);
  right: 0;
  bottom: 0;
  width: min(95%, 1280px);
  z-index: 130;
  display: flex;
  flex-direction: column;
  background: var(--surface);
  overflow: hidden;
  outline: none;
}

@media (max-width: 640px) {
  .browser-panel {
    width: 100%;
  }
}

.browser-panel__header {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: var(--space-sm);
  height: 46px;
  padding: 0 var(--space-sm);
}

.browser-panel__tabs {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: var(--space-xs);
  overflow: hidden;
}

.browser-panel__tabs > .btn-icon {
  flex-shrink: 0;
}

.browser-panel__tab {
  flex: 0 1 auto;
  min-width: 0;
  display: flex;
  align-items: center;
  max-width: 220px;
  height: var(--control-h);
  overflow: hidden;
  color: var(--muted);
}

.browser-panel__tab:hover {
  color: var(--text);
}

.browser-panel__tab--selected {
  background: var(--surface-2);
  color: var(--text);
  min-width: min(96px, 40%);
}

.browser-panel__tab:not(.browser-panel__tab--selected) .btn-icon--small {
  flex-shrink: 999;
  min-width: 0;
  overflow: hidden;
  justify-content: flex-start;
  padding-inline: 0;
}

.browser-panel__tab:not(.browser-panel__tab--selected) .btn-icon--small > * {
  flex-shrink: 0;
  margin-inline: var(--space-xs);
}

.browser-panel__tab--selected .btn-icon--small {
  flex-shrink: 0;
}

.browser-panel__tab-name {
  display: flex;
  align-items: center;
  gap: var(--space-sm);
  min-width: 0;
  height: 100%;
  padding: 0 var(--space-sm);
  background: none;
  color: inherit;
  font: 500 var(--fs-body) var(--font-ui);
}

.browser-panel__tab-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.browser-panel__tab-mark {
  flex-shrink: 0;
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--pink);
}

.browser-panel__toolbar {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: var(--space-xs);
  padding: 0 var(--space-sm) var(--space-sm);
}

.browser-panel__nav:disabled {
  color: var(--muted);
  opacity: 0.45;
}

.browser-panel__address {
  flex: 1;
  min-width: 0;
}

.browser-panel__address input {
  width: 100%;
}

.browser-panel__keyboard[aria-pressed='true'] {
  background: var(--surface-2);
  color: var(--text);
}

@media not all and (pointer: coarse) {
  .browser-panel__keyboard {
    display: none;
  }
}

.browser-panel__handoff {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-md);
  margin: 0 var(--space-sm) var(--space-sm);
  padding: var(--space-sm) var(--space-sm) var(--space-sm) var(--space-md);
  background: var(--surface-2);
  color: var(--text);
}

.browser-panel__handoff-text {
  min-width: 0;
}

.browser-panel__body {
  position: relative;
  flex: 1;
  min-height: 0;
  background: var(--bg);
}

.browser-panel__empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: var(--space-md);
  height: 100%;
  padding: var(--space-lg);
}

.browser-panel__empty-title {
  margin: 0;
  font: 600 var(--fs-title) var(--font-ui);
  color: var(--text);
}

.browser-panel__empty-row {
  display: flex;
  gap: var(--space-sm);
  width: min(480px, 100%);
}

.browser-panel__empty-row input {
  flex: 1;
  min-width: 0;
}
</style>
