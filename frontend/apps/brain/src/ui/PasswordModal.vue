<script lang="ts">
import { ref } from 'vue';
import type { Account } from '../api/accounts';

interface PasswordModalState {
  account: Account;
  password: string;
  isNew: boolean;
}

const state = ref<PasswordModalState | null>(null);
const copied = ref(false);
let copyTimer = 0;

export function openPasswordModal(account: Account, password: string, isNew: boolean): void {
  window.clearTimeout(copyTimer);
  copied.value = false;
  state.value = { account, password, isNew };
}

export function closePasswordModal(): void {
  window.clearTimeout(copyTimer);
  state.value = null;
}
</script>

<script setup lang="ts">
import { computed } from 'vue';
import { Icon } from '@chalie/shared';
import BrainModal from './BrainModal.vue';

const modalOpen = computed({
  get: () => state.value !== null,
  set: (open: boolean) => {
    if (!open) closePasswordModal();
  },
});

const modalName = computed(() => {
  const account = state.value?.account;
  return account ? account.name || account.username : '';
});

const bodyText = computed(() => {
  if (state.value === null) return '';
  const name = modalName.value;
  return state.value.isNew
    ? `Copy it and send it to ${name}. ${name} signs in with this password.`
    : `Copy it and send it to ${name}. ${name} is signed out on every device and signs in again with this password.`;
});

async function copy(): Promise<void> {
  if (state.value === null) return;
  try {
    await navigator.clipboard.writeText(state.value.password);
    copied.value = true;
    window.clearTimeout(copyTimer);
    copyTimer = window.setTimeout(() => {
      copied.value = false;
    }, 2000);
  } catch {
    copied.value = false;
  }
}
</script>

<template>
  <BrainModal v-model="modalOpen" size="sm">
    <div v-if="state" class="modal-header">
      <h3>{{ modalName }}'s new password</h3>
    </div>
    <p v-if="state" class="modal-desc">{{ bodyText }}</p>
    <div v-if="state" class="pw-box">
      <input class="pw-input" type="text" readonly :value="state.password" aria-label="Password" />
      <button type="button" class="pw-copy" @click="copy">
        <Icon name="copy" :size="16" />
        <span>{{ copied ? 'Copied' : 'Copy' }}</span>
      </button>
    </div>
    <div v-if="state" class="pw-notice">
      <Icon name="eye-off" :size="16" />
      <span>You won't see this password again once you close this window.</span>
    </div>
    <div v-if="state" class="form-actions">
      <button type="button" class="btn btn-primary" @click="closePasswordModal()">Done</button>
    </div>
  </BrainModal>
</template>

<style scoped>
.pw-box {
  display: flex;
  align-items: center;
  gap: var(--space-sm);
  padding: var(--space-xs) var(--space-xs) var(--space-xs) var(--space-md);
  margin-bottom: var(--space-md);
  background: var(--surface-2);
  border-radius: var(--radius);
}

.pw-input {
  flex: 1;
  min-width: 0;
  padding: 0;
  background: transparent;
  border: none;
  color: var(--text);
  font-family: var(--font-mono);
  font-size: var(--fs-mono);
}

.pw-copy {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 6px 10px;
  background: transparent;
  color: var(--muted);
  border-radius: var(--radius);
  white-space: nowrap;
  cursor: pointer;
}

.pw-copy:hover { background: var(--cell); color: var(--text); }

.pw-notice {
  display: flex;
  align-items: flex-start;
  gap: var(--space-sm);
  padding: var(--space-sm) var(--space-md);
  margin-bottom: var(--space-md);
  background: color-mix(in srgb, var(--ask) 14%, transparent);
  color: var(--ask-text);
  font-size: var(--fs-body);
}

.pw-notice .icon { margin-top: 2px; }
</style>