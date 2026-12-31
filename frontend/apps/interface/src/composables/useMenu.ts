import { nextTick, onBeforeUnmount, onMounted, ref } from 'vue';

const ITEM_SELECTOR = '[role^="menuitem"]:not(:disabled)';

export function useMenu() {
  const wrapRef = ref<HTMLElement | null>(null);
  const triggerRef = ref<HTMLButtonElement | null>(null);
  const menuRef = ref<HTMLElement | null>(null);
  const menuOpen = ref(false);

  function closeMenu(): void {
    menuOpen.value = false;
  }

  async function focusFirstItem(): Promise<void> {
    await nextTick();
    menuRef.value?.querySelector<HTMLElement>(ITEM_SELECTOR)?.focus();
  }

  function onMenuKeydown(e: KeyboardEvent): void {
    if (e.key === 'Escape') {
      e.stopPropagation();
      closeMenu();
      triggerRef.value?.focus();
      return;
    }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    const items = Array.from(menuRef.value?.querySelectorAll<HTMLElement>(ITEM_SELECTOR) ?? []);
    const at = items.indexOf(document.activeElement as HTMLElement);
    const step = e.key === 'ArrowDown' ? 1 : -1;
    items[(at + step + items.length) % items.length]?.focus();
  }

  function onDocumentClick(e: MouseEvent): void {
    const wrap = wrapRef.value;
    if (menuOpen.value && !(wrap && e.composedPath().includes(wrap))) closeMenu();
  }

  onMounted(() => document.addEventListener('click', onDocumentClick));
  onBeforeUnmount(() => document.removeEventListener('click', onDocumentClick));

  return { wrapRef, triggerRef, menuRef, menuOpen, closeMenu, focusFirstItem, onMenuKeydown };
}
