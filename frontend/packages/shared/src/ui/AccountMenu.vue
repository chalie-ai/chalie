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
const panelStyle = ref<Record<string, string>>({});

const ITEM_SELECTOR = '[role^="menuitem"]:not(:disabled)';

function updatePanelPosition(): void {
  const rect = triggerRef.value?.getBoundingClientRect();
  if (!rect) return;
  panelStyle.value = {
    top: `calc(${rect.bottom}px + var(--space-xs))`,
    right: `${window.innerWidth - rect.right}px`,
  };
}

function onWindowResize(): void {
  if (menuOpen.value) updatePanelPosition();
}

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
  if (menuOpen.value) {
    updatePanelPosition();
    focusFirstItem();
  }
}

function onMenuKeydown(e: KeyboardEvent): void {
  if (e.key !== 'Escape') return;
  e.stopPropagation();
  closeMenu();
  triggerRef.value?.focus();
}

function onDocumentClick(e: MouseEvent): void {
  if (!menuOpen.value) return;
  const path = e.composedPath();
  const wrap = wrapRef.value;
  const panel = menuRef.value;
  const inside = (wrap && path.includes(wrap)) || (panel && path.includes(panel));
  if (!inside) closeMenu();
}

onMounted(() => {
  document.addEventListener('click', onDocumentClick);
  window.addEventListener('resize', onWindowResize);
});

onBeforeUnmount(() => {
  document.removeEventListener('click', onDocumentClick);
  window.removeEventListener('resize', onWindowResize);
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

    <Teleport to="body">
      <div
        v-if="menuOpen"
        ref="menuRef"
        class="account-menu__panel"
        :style="panelStyle"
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
    </Teleport>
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
  position: fixed;
  z-index: 200;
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