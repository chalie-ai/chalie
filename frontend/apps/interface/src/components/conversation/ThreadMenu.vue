<!-- The open thread's head control: a hamburger that opens the two things a
     thread can be changed into — archived (or restored) here, renamed by the
     panel that owns the title. Opening and closing follow InputDock's model
     menu: the trigger toggles, a click outside is read from the click's path,
     Escape goes back to the trigger, arrows walk the items. -->
<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from 'vue';
import { Archive, Menu, Pencil, RotateCcw } from '@lucide/vue';
import { useSessionStore } from '../../stores/session';

const props = defineProps<{ turnId: number; type: string; archived: boolean }>();

/** Renaming is the panel's: it holds the title the new name replaces. */
const emit = defineEmits<{ rename: [] }>();

const session = useSessionStore();

const wrapRef = ref<HTMLElement | null>(null);
const triggerRef = ref<HTMLButtonElement | null>(null);
const menuRef = ref<HTMLElement | null>(null);
const menuOpen = ref(false);

/** Focus the first item once the menu has rendered, as the model menu does. */
function focusFirstItem(): void {
  void nextTick(() => {
    menuRef.value?.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
  });
}

function closeMenu(): void {
  menuOpen.value = false;
}

function toggleMenu(): void {
  if (menuOpen.value) return closeMenu();
  menuOpen.value = true;
  focusFirstItem();
}

/** Escape closes and hands focus back to the trigger — and never reaches the
 *  panel's own Escape handler, which would have closed the thread. Arrows move
 *  between items, wrapping. Enter picks through the item's own click. */
function onMenuKeydown(e: KeyboardEvent): void {
  if (e.key === 'Escape') {
    e.stopPropagation();
    closeMenu();
    triggerRef.value?.focus();
    return;
  }
  if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
  e.preventDefault();
  const items = Array.from(menuRef.value?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []);
  const at = items.indexOf(document.activeElement as HTMLElement);
  const step = e.key === 'ArrowDown' ? 1 : -1;
  items[(at + step + items.length) % items.length]?.focus();
}

function chooseArchive(): void {
  closeMenu();
  void session.setThreadArchived(props.turnId, props.type, !props.archived);
}

function chooseRename(): void {
  closeMenu();
  emit('rename');
}

/** Where a click landed is read from its path, fixed when it was dispatched:
 *  choosing an item closes the menu, so by the time the click reaches the
 *  document the item has already left the page and is not inside the wrap. */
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
</script>

<template>
  <div ref="wrapRef" class="thread-menu">
    <button
      ref="triggerRef"
      type="button"
      class="btn-icon thread-menu__trigger"
      aria-label="Thread options"
      aria-haspopup="menu"
      :aria-expanded="menuOpen"
      @click.stop="toggleMenu"
    >
      <Menu :size="16" aria-hidden="true" />
    </button>

    <div
      v-if="menuOpen"
      ref="menuRef"
      class="thread-menu__menu"
      role="menu"
      aria-label="Thread options"
      @keydown="onMenuKeydown"
    >
      <button type="button" class="thread-menu__item" role="menuitem" @click="chooseArchive">
        <RotateCcw v-if="archived" :size="16" aria-hidden="true" />
        <Archive v-else :size="16" aria-hidden="true" />
        <span>{{ archived ? 'Restore' : 'Archive' }}</span>
      </button>
      <button type="button" class="thread-menu__item" role="menuitem" @click="chooseRename">
        <Pencil :size="16" aria-hidden="true" />
        <span>Rename</span>
      </button>
    </div>
  </div>
</template>

<style scoped lang="scss">
.thread-menu {
  position: relative;
  flex-shrink: 0;
}

// The same footprint as a thread's archive control, so the header does not
// shift when the button changes.
.thread-menu__trigger {
  width: var(--control-h);
  height: var(--control-h);
  padding: 0;
  border-radius: var(--radius);
}

.thread-menu__trigger:hover {
  background: var(--cell);
}

// The model menu's layout, hung under the trigger and lined up with its right
// edge. It floats over the thread, which is already the surface colour, so it
// is set apart by the next fill up rather than a border.
.thread-menu__menu {
  position: absolute;
  top: 100%;
  right: 0;
  z-index: 200;
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin-top: 6px;
  padding: var(--space-xs);
  min-width: 168px;
  background: var(--surface-2);
  border-radius: var(--radius);
}

.thread-menu__item {
  display: flex;
  align-items: center;
  gap: var(--space-sm);
  height: var(--control-h);
  padding: 0 var(--space-sm);
  border-radius: var(--radius);
  background: transparent;
  text-align: left;
  white-space: nowrap;
  font-size: var(--fs-body);
  color: var(--text);
  cursor: pointer;
}

.thread-menu__item:hover {
  background: var(--cell);
}
</style>
