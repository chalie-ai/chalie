<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from 'vue';
import type { AuthAccount } from '../types/account';
import { logout } from '../services/logout';
import Avatar from './Avatar.vue';
import { Icon } from './Icon';

defineProps<{ account: AuthAccount }>();

const wrapRef = ref<HTMLElement | null>(null);
const triggerRef = ref<HTMLButtonElement | null>(null);
const menuRef = ref<HTMLElement | null>(null);
const menuOpen = ref(false);

const ITEM_SELECTOR = '[role^="menuitem"]:not(:disabled)';

function closeMenu(): void {
  menuOpen.value = false;
}

function focusFirstItem(): void {
  void nextTick(() => {
    menuRef.value?.querySelector<HTMLElement>(ITEM_SELECTOR)?.focus();
  });
}

function toggleMenu(): void {
  menuOpen.value = !menuOpen.value;
  if (menuOpen.value) focusFirstItem();
}

function onMenuKeydown(e: KeyboardEvent): void {
  if (e.key !== 'Escape') return;
  e.stopPropagation();
  closeMenu();
  triggerRef.value?.focus();
}

function onDocumentClick(e: MouseEvent): void {
  const wrap = wrapRef.value;
  if (menuOpen.value && !(wrap && e.composedPath().includes(wrap))) closeMenu();
}

onMounted(() => {
  document.addEventListener('click', onDocumentClick);
});

onBeforeUnmount(() => {
  document.removeEventListener('click', onDocumentClick);
});

function openProfile(): void {
  closeMenu();
  window.location.assign('/brain/profile');
}

function chooseLogout(): void {
  closeMenu();
  void logout();
}
</script>

<template>
  <div ref="wrapRef" class="account-menu">
    <button
      ref="triggerRef"
      type="button"
      class="account-menu__trigger"
      aria-label="Account menu"
      aria-haspopup="menu"
      :aria-expanded="menuOpen"
      draggable="false"
      @click.stop="toggleMenu"
    >
      <Avatar :user-id="account.id" :avatar="account.avatar" :size="32" />
    </button>

    <div
      v-if="menuOpen"
      ref="menuRef"
      class="account-menu__panel"
      role="menu"
      aria-label="Account menu"
      @click.stop
      @keydown="onMenuKeydown"
    >
      <button type="button" class="account-menu__item" role="menuitem" @click="openProfile">
        <Icon name="user" :size="16" />
        <span class="account-menu__label">Profile</span>
      </button>
      <button type="button" class="account-menu__item" role="menuitem" @click="chooseLogout">
        <Icon name="log-out" :size="16" />
        <span class="account-menu__label">Log out</span>
      </button>
    </div>
  </div>
</template>

<style scoped>
.account-menu { position: relative; display: inline-block; }
.account-menu__trigger {
  display: flex;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: transparent;
  line-height: 0;
  cursor: pointer;
}
.account-menu__panel {
  position: absolute;
  top: calc(100% + var(--space-xs));
  right: 0;
  z-index: 20;
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 160px;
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
.account-menu__label { flex: 1; }
</style>