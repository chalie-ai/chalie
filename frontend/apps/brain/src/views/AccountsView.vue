<script setup lang="ts">
import { Avatar, Icon, LoadingSkeleton, useAsyncResource } from '@chalie/shared';
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import type { Account, CreatedAccount } from '../api/accounts';
import { accounts } from '../api/accounts';
import { apiErrorMessage } from '../api/http';
import { useConfirm } from '../composables/useConfirm';
import PasswordModal, { openPasswordModal } from '../ui/PasswordModal.vue';
import AccountFormModal from './accounts/AccountFormModal.vue';
import DeleteAccountModal from './accounts/DeleteAccountModal.vue';

const { confirm } = useConfirm();

const {
  data: accountsData,
  loading,
  error: loadError,
  reload,
} = useAsyncResource(() => accounts.list(), { initial: [] as Account[] });

const actionError = ref<string | null>(null);

const visibleError = computed(() =>
  loadError.value !== null ? apiErrorMessage(loadError.value, 'Failed to load accounts') : actionError.value,
);

const menuOpenId = ref<string | null>(null);
const triggers = new Map<string, HTMLButtonElement>();

function idOf(account: Account): string {
  return String(account.id);
}

function displayName(account: Account): string {
  return account.name || account.username;
}

function setTrigger(id: string, el: unknown): void {
  if (el instanceof Element) triggers.set(id, el as HTMLButtonElement);
  else triggers.delete(id);
}

function closeMenu(): void {
  menuOpenId.value = null;
}

function toggleMenu(account: Account): void {
  const id = idOf(account);
  menuOpenId.value = menuOpenId.value === id ? null : id;
}

function onMenuKeydown(e: KeyboardEvent, account: Account): void {
  if (e.key !== 'Escape') return;
  e.stopPropagation();
  closeMenu();
  triggers.get(idOf(account))?.focus();
}

function onDocumentClick(e: MouseEvent): void {
  if (menuOpenId.value === null) return;
  if (!(e.target instanceof Element && e.target.closest('.account-menu'))) closeMenu();
}

onMounted(() => {
  document.addEventListener('click', onDocumentClick);
});

onBeforeUnmount(() => {
  document.removeEventListener('click', onDocumentClick);
});

function pick(action: () => void): void {
  closeMenu();
  action();
}

const showForm = ref(false);
const formAccount = ref<Account | null>(null);
const showDelete = ref(false);
const deleteAccount = ref<Account | null>(null);

function openCreate(): void {
  formAccount.value = null;
  showForm.value = true;
}

function openEdit(account: Account): void {
  formAccount.value = account;
  showForm.value = true;
}

function openDelete(account: Account): void {
  deleteAccount.value = account;
  showDelete.value = true;
}

async function onAccountCreated(created: CreatedAccount): Promise<void> {
  await reload();
  openPasswordModal(created, created.password, true);
}

async function onAccountSaved(): Promise<void> {
  await reload();
}

async function onAccountDeleted(): Promise<void> {
  await reload();
}

async function changePassword(account: Account): Promise<void> {
  const name = displayName(account);
  const ok = await confirm({
    title: 'Change Password',
    desc: `Make a new password for ${name}? ${name} is signed out on every device.`,
    confirmLabel: 'Change password',
  });
  if (!ok) return;
  actionError.value = null;
  try {
    const { password } = await accounts.newPassword(account.id);
    openPasswordModal(account, password, false);
  } catch (e) {
    actionError.value = apiErrorMessage(e, 'Could not change the password');
  }
}

async function deactivate(account: Account): Promise<void> {
  const name = displayName(account);
  const ok = await confirm({
    title: 'Deactivate Account',
    desc: `${name} is signed out everywhere and can't sign in until you reactivate the account. Their schedules pause.`,
    confirmLabel: 'Deactivate',
    confirmClass: 'btn-danger',
  });
  if (!ok) return;
  actionError.value = null;
  try {
    await accounts.deactivate(account.id);
    await reload();
  } catch (e) {
    actionError.value = apiErrorMessage(e, 'Could not deactivate the account');
  }
}

async function reactivate(account: Account): Promise<void> {
  actionError.value = null;
  try {
    await accounts.reactivate(account.id);
    await reload();
  } catch (e) {
    actionError.value = apiErrorMessage(e, 'Could not reactivate the account');
  }
}
</script>

<template>
  <div class="panel-header">
    <h2>Accounts</h2>
    <button
      type="button"
      class="add-btn"
      aria-label="Add account"
      title="Add account"
      @click="openCreate"
    >
      <Icon name="plus" :size="16" />
    </button>
  </div>

  <p class="panel-desc">
    Everyone here shares this Chalie's providers, MCP servers and files. Threads, memories,
    connections, lists, schedules, policies and personality are each person's own.
  </p>

  <p v-if="visibleError" class="page-error" role="alert">{{ visibleError }}</p>

  <LoadingSkeleton v-if="loading" class="loading" :rows="4" />

  <template v-else>
    <div v-for="account in accountsData" :key="account.id" class="account-card">
      <Avatar :user-id="Number(account.id)" :avatar="account.avatar" :size="32" />
      <div class="account-info">
        <div class="account-name">{{ displayName(account) }}</div>
        <div v-if="account.name && account.name !== account.username" class="account-username">
          {{ account.username }}
        </div>
      </div>
      <div class="account-chips">
        <span v-if="account.is_master" class="badge badge-muted">Master</span>
        <span v-if="account.active" class="badge badge-success">Active</span>
        <span v-else class="badge badge-danger">Deactivated</span>
      </div>
      <div v-if="!account.is_master" class="account-menu">
        <button
          :ref="(el) => setTrigger(idOf(account), el)"
          type="button"
          class="icon-btn"
          aria-label="Account menu"
          aria-haspopup="menu"
          :aria-expanded="menuOpenId === idOf(account)"
          @click.stop="toggleMenu(account)"
        >
          <Icon name="ellipsis" :size="16" />
        </button>
        <div
          v-if="menuOpenId === idOf(account)"
          class="account-menu__panel"
          role="menu"
          aria-label="Account menu"
          @click.stop
          @keydown="onMenuKeydown($event, account)"
        >
          <button
            type="button"
            class="account-menu__item"
            role="menuitem"
            @click="pick(() => openEdit(account))"
          >
            <Icon name="pencil" :size="16" />
            <span class="account-menu__label">Edit account</span>
          </button>
          <button
            type="button"
            class="account-menu__item"
            role="menuitem"
            @click="pick(() => changePassword(account))"
          >
            <Icon name="key" :size="16" />
            <span class="account-menu__label">Change password</span>
          </button>
          <button
            v-if="account.active"
            type="button"
            class="account-menu__item"
            role="menuitem"
            @click="pick(() => deactivate(account))"
          >
            <Icon name="circle-slash" :size="16" />
            <span class="account-menu__label">Deactivate</span>
          </button>
          <button
            v-else
            type="button"
            class="account-menu__item"
            role="menuitem"
            @click="pick(() => reactivate(account))"
          >
            <Icon name="power" :size="16" />
            <span class="account-menu__label">Reactivate</span>
          </button>
          <div class="account-menu__divider"></div>
          <button
            type="button"
            class="account-menu__item account-menu__item--danger"
            role="menuitem"
            @click="pick(() => openDelete(account))"
          >
            <Icon name="trash-2" :size="16" />
            <span class="account-menu__label">Delete account</span>
          </button>
        </div>
      </div>
    </div>
  </template>

  <PasswordModal />

  <AccountFormModal
    v-model="showForm"
    :account="formAccount"
    @created="onAccountCreated"
    @saved="onAccountSaved"
  />

  <DeleteAccountModal v-model="showDelete" :account="deleteAccount" @deleted="onAccountDeleted" />
</template>

<style scoped>
.page-error { color: var(--deny-text); margin: 0 0 var(--space-md); font-size: var(--fs-body); }

.account-card {
  display: flex;
  align-items: center;
  gap: var(--space-md);
  padding: var(--space-md);
  margin-bottom: var(--space-sm);
  border-radius: var(--radius-card);
  background: var(--surface);
  position: relative;
}

.account-info { flex: 1; min-width: 0; }
.account-name { font-weight: 600; overflow-wrap: anywhere; }
.account-username { font-size: var(--fs-mono); color: var(--muted); }
.account-chips { display: flex; gap: var(--space-xs); flex-wrap: wrap; }

.account-menu { position: relative; flex-shrink: 0; }

.account-menu__panel {
  position: absolute;
  top: calc(100% + var(--space-xs));
  right: 0;
  z-index: 20;
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 190px;
  max-width: calc(100vw - 24px);
  padding: var(--space-xs);
  border-radius: var(--radius-card);
  background: var(--menu-bg);
  box-shadow: var(--shadow-menu);
}

.account-menu__item {
  display: flex;
  align-items: center;
  gap: var(--space-sm);
  min-height: var(--control-h);
  padding: 0 var(--space-sm);
  border: none;
  border-radius: var(--radius);
  background: transparent;
  color: var(--text);
  font-family: var(--font-ui);
  font-size: var(--fs-body);
  text-align: left;
  white-space: nowrap;
  cursor: pointer;
}

.account-menu__item:hover { background: var(--menu-hover); }
.account-menu__item--danger { color: var(--deny-text); }
.account-menu__label { flex: 1; }

.account-menu__divider { height: 1px; margin: var(--space-xs) 0; background: var(--line); }
</style>