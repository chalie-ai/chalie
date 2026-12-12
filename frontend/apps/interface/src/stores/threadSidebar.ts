/**
 * Thread sidebar store — WHERE the one thread list shows while a thread is open.
 *
 * There is still only one list: App keeps the home `ConversationFeed` mounted and
 * this store decides where it sits — the whole page with no thread open, a docked
 * column on the left with a thread open, an overlay under a scrim below the
 * breakpoint, or nowhere when the person has collapsed it. What is IN it stays the
 * feed's business (its groups, its pages, its surfaces), so nothing here duplicates
 * a fetch, a surface id or a fold key.
 *
 * At `SIDEBAR_BREAKPOINT_PX` or wider the sidebar docks, and the collapsed choice
 * is remembered for this viewer under `chalie:thread-sidebar` — only the collapsed
 * state is written, so no key at all, a value from another version or storage that
 * throws all read as the default: expanded.
 *
 * Below it the same list is an overlay: closed by default, opened by the thread
 * header's toggle, closed again by Escape, by a scrim click or by choosing a row.
 * Focus moves into the list as the overlay opens and back to the toggle as it
 * closes, so the way out of a closed overlay is the control that opened it.
 */
import { computed, nextTick, ref, shallowRef, watch } from 'vue';
import { defineStore } from 'pinia';
import { useSessionStore } from './session';
import { lsGet, lsSet } from '../utils/storage';

/** Below this viewport width the sidebar cannot dock: it becomes an overlay. */
export const SIDEBAR_BREAKPOINT_PX = 1024;

/** Per-viewer memory of the desktop sidebar: only a collapsed sidebar is written. */
const COLLAPSED_KEY = 'chalie:thread-sidebar';

/** The remembered state — collapsed only when storage says so, in so many words.
 *  No key, an unreadable storage, or any other value is the default: expanded. */
function readExpanded(): boolean {
  return lsGet(COLLAPSED_KEY) !== 'collapsed';
}

function writeExpanded(expanded: boolean): void {
  lsSet(COLLAPSED_KEY, expanded ? 'expanded' : 'collapsed');
}

function readWide(): boolean {
  return window.innerWidth >= SIDEBAR_BREAKPOINT_PX;
}

export const useThreadSidebarStore = defineStore('threadSidebar', () => {
  const session = useSessionStore();

  /** The viewport is wide enough to dock the sidebar. */
  const wide = ref(readWide());
  /** The desktop sidebar, as the person left it. */
  const expanded = ref(readExpanded());
  /** Below the breakpoint, whether the overlay is showing. Always closed to start
   *  with: a phone opens on the thread, and the list is reached on purpose. */
  const overlayOpen = ref(false);

  // Registered by the two components that own the controls, so the store can move
  // focus between them without either reaching for the other's element.
  const toggleRef = shallowRef<HTMLElement | null>(null);
  const listRef = shallowRef<HTMLElement | null>(null);

  /** The list docked on the left, the thread panel beside it. */
  const docked = computed(() => session.threadOpen && wide.value && expanded.value);
  /** The list as a left overlay over the thread, with a scrim behind it. */
  const overlay = computed(() => session.threadOpen && !wide.value && overlayOpen.value);
  /** The list is showing as a sidebar, either way. */
  const showing = computed(() => docked.value || overlay.value);
  /** The list is on the page at all: the whole page, or as a sidebar. */
  const visible = computed(() => !session.threadOpen || showing.value);

  /** Close the overlay and hand focus back to the toggle that opened it. */
  function closeOverlay(): void {
    if (!overlayOpen.value) return;
    overlayOpen.value = false;
    void nextTick(() => toggleRef.value?.focus());
  }

  /** Open the overlay and move focus into the list it shows. */
  function openOverlay(): void {
    overlayOpen.value = true;
    void nextTick(() => listRef.value?.focus());
  }

  /** The header's toggle: on a wide screen it collapses or expands the docked
   *  sidebar and remembers the choice; on a narrow one it is the way in and out
   *  of the overlay — and the only way back to the list from a phone. */
  function toggle(): void {
    if (wide.value) {
      expanded.value = !expanded.value;
      writeExpanded(expanded.value);
      return;
    }
    if (overlayOpen.value) closeOverlay();
    else openOverlay();
  }

  /** Keep the store's view of the viewport current — App.vue calls this on mount
   *  and on every resize, so the width is read where the page's own layout
   *  listeners already live rather than from a listener of the store's own. */
  function syncViewport(): void {
    const isWide = readWide();
    // Only crossing the breakpoint matters: a resize within one kind of viewport
    // (a phone's keyboard, a scrollbar appearing) must not close an open overlay.
    if (isWide === wide.value) return;
    wide.value = isWide;
    // Crossing changes the sidebar's kind, not the person's choice: an overlay
    // overtaken by a wide viewport closes, so the docked sidebar it becomes is
    // the one they left off with.
    overlayOpen.value = false;
  }

  // Closing the thread takes the overlay with it: on the home page the list IS
  // the page, and the next thread opens as a phone left it — overlay closed.
  watch(
    () => session.threadOpen,
    (open) => {
      if (!open) overlayOpen.value = false;
    },
  );

  return {
    wide,
    expanded,
    overlayOpen,
    toggleRef,
    listRef,
    docked,
    overlay,
    showing,
    visible,
    toggle,
    openOverlay,
    closeOverlay,
    syncViewport,
  };
});
