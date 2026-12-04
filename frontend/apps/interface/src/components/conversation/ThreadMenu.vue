<!-- The open thread's head control: a hamburger over the things a thread can be
     changed into — archived (or restored) here, renamed by the panel that owns
     the title, and filed under a project through the Project item, which opens
     two views in the same menu: the list to pick one from (with "No project" to
     take it out of one), and a form to make a new one with a colour. Each view
     has a row back, as InputDock's model menu does. An archived thread offers
     only Restore; a working one cannot be archived, so its Archive item is
     disabled until the turn frees. Opening and closing follow InputDock's model
     menu: the trigger toggles, a click outside is read from the click's path,
     Escape goes back to the trigger from any view, and arrows walk the items. -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { Archive, Check, ChevronLeft, ChevronRight, Folder, Menu, Pencil, Plus, RotateCcw } from '@lucide/vue';
import { useSessionStore } from '../../stores/session';
import { useProjectsStore } from '../../stores/projects';
import { PROJECT_COLOURS } from '../../api/projects';
import { isTurnWorking } from '../../utils/turnDom';

const props = defineProps<{
  turnId: number;
  type: string;
  archived: boolean;
  /** The project the thread is filed under; null is Uncategorised. */
  projectId: number | null;
}>();

/** Renaming is the panel's: it holds the title the new name replaces. */
const emit = defineEmits<{ rename: [] }>();

const session = useSessionStore();
const projects = useProjectsStore();

const wrapRef = ref<HTMLElement | null>(null);
const triggerRef = ref<HTMLButtonElement | null>(null);
const menuRef = ref<HTMLElement | null>(null);
/** The Project row, so the projects view can hand focus back where it came from. */
const projectItemRef = ref<HTMLButtonElement | null>(null);
const formRef = ref<HTMLFormElement | null>(null);
const nameRef = ref<HTMLInputElement | null>(null);
const menuOpen = ref(false);
/** Whether the thread is working as the menu opens — read once, here: the
 *  menu is a snapshot of what can be done to the thread right now, and a turn
 *  finishing behind an open menu is no reason to change its items under way. */
const working = ref(false);

/** Which of the menu's three views is showing. The menu is one element that
 *  swaps its contents, so a view switch keeps the open click path valid. */
const view = ref<'main' | 'projects' | 'new'>('main');

/** Rows the arrows walk: items and the radio rows alike, skipping a disabled
 *  one — focus must land where a choice can be made. */
const ITEM_SELECTOR = '[role^="menuitem"]:not(:disabled)';

/** Focus the first item of the view once it has rendered, as the model menu does. */
function focusFirstItem(): void {
  void nextTick(() => {
    menuRef.value?.querySelector<HTMLElement>(ITEM_SELECTOR)?.focus();
  });
}

function closeMenu(): void {
  menuOpen.value = false;
}

function toggleMenu(): void {
  if (menuOpen.value) return closeMenu();
  working.value = isTurnWorking(props.turnId, props.type);
  // Opening always starts at the top of the menu, wherever it last left off.
  view.value = 'main';
  menuOpen.value = true;
  // The list of projects is the projects view's content; asking as the menu
  // opens means it is there when the person gets to it. `load` never rejects.
  void projects.load();
  focusFirstItem();
}

/** Escape closes the whole menu from any view and hands focus back to the
 *  trigger — and never reaches the panel's own Escape handler, which would
 *  have closed the thread. Arrows move between the usable items, wrapping past
 *  a disabled one. Enter picks through the item's own click. */
function onMenuKeydown(e: KeyboardEvent): void {
  if (e.key === 'Escape') {
    e.stopPropagation();
    closeMenu();
    triggerRef.value?.focus();
    return;
  }
  if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
  // In the new-project view the field and the colour group own their own keys;
  // walking out of a half-written name would strand it.
  if (formRef.value?.contains(document.activeElement)) return;
  e.preventDefault();
  const items = Array.from(menuRef.value?.querySelectorAll<HTMLElement>(ITEM_SELECTOR) ?? []);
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

/* ── The project views ─────────────────────────────────────────────────── */

function openProjects(): void {
  view.value = 'projects';
  focusFirstItem();
}

/** Back out of the projects view to the row that opened it. */
function backToMain(): void {
  view.value = 'main';
  void nextTick(() => projectItemRef.value?.focus());
}

function backToProjects(): void {
  view.value = 'projects';
  focusFirstItem();
}

function openNewProject(): void {
  view.value = 'new';
  void nextTick(() => nameRef.value?.focus());
}

/** Filing the thread ends the menu's business: it closes, gives focus back to
 *  the trigger, and asks the session store to move the thread — which reports
 *  its own failure. Choosing what the thread is already under changes nothing,
 *  so it only closes. */
function chooseProject(projectId: number | null): void {
  closeMenu();
  triggerRef.value?.focus();
  if (projectId === props.projectId) return;
  void session.setThreadProject(props.turnId, props.type, projectId);
}

const name = ref('');
const colour = ref<string>(PROJECT_COLOURS[0]);
/** Why the last create was refused — the server's own words, or the store's. */
const createError = ref('');
const creating = ref(false);
const canCreate = computed(() => name.value.trim() !== '' && !creating.value);

/** A new name to try: an old refusal stops applying the moment it changes. */
watch(name, () => {
  createError.value = '';
});

/** The colour keys read as words, not as identifiers. */
const colourLabel = (key: string): string => key.charAt(0).toUpperCase() + key.slice(1);

/** The swatch buttons by colour, so an arrow can follow the pick it just made. */
const colourRefs = new Map<string, HTMLButtonElement>();
function collectColourRef(key: string, el: unknown): void {
  if (el instanceof HTMLButtonElement) colourRefs.set(key, el);
  else colourRefs.delete(key);
}

/** Left/Right move the colour choice as a native radio group does, one tab
 *  stop for the whole group; the chosen swatch is the reachable one. */
function onColourKeydown(e: KeyboardEvent): void {
  if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
  e.preventDefault();
  const keys: readonly string[] = PROJECT_COLOURS;
  const at = keys.indexOf(colour.value);
  const step = e.key === 'ArrowLeft' ? -1 : 1;
  colour.value = keys[(at + step + keys.length) % keys.length];
  void nextTick(() => colourRefs.get(colour.value)?.focus());
}

/** `projects.create` answers a refusal with its reason rather than throwing, so
 *  a string back is the thing to show the person; the project itself means the
 *  thread can be filed under it. */
async function createProject(): Promise<void> {
  const trimmed = name.value.trim();
  if (!trimmed || creating.value) return;
  creating.value = true;
  const created = await projects.create(trimmed, colour.value);
  creating.value = false;
  if (typeof created === 'string') {
    createError.value = created;
    return;
  }
  name.value = '';
  createError.value = '';
  colour.value = PROJECT_COLOURS[0];
  closeMenu();
  triggerRef.value?.focus();
  void session.setThreadProject(props.turnId, props.type, created.id);
}

/* ── Open/closing ──────────────────────────────────────────────────────── */

/** Where a click landed is read from its path, fixed when it was dispatched:
 *  choosing an item closes the menu and a view switch replaces the row clicked,
 *  so by the time the click reaches the document that row is not in the page —
 *  its path still names the wrap. */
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
      <template v-if="view === 'main'">
        <!-- An archived thread has one change left to make: restore it. -->
        <button
          type="button"
          class="thread-menu__item"
          role="menuitem"
          :disabled="!archived && working"
          :title="!archived && working ? 'Archive once it finishes' : undefined"
          @click="chooseArchive"
        >
          <RotateCcw v-if="archived" :size="16" aria-hidden="true" />
          <Archive v-else :size="16" aria-hidden="true" />
          <span>{{ archived ? 'Restore' : 'Archive' }}</span>
        </button>
        <button
          v-if="!archived"
          type="button"
          class="thread-menu__item"
          role="menuitem"
          @click="chooseRename"
        >
          <Pencil :size="16" aria-hidden="true" />
          <span>Rename</span>
        </button>
        <button
          v-if="!archived"
          ref="projectItemRef"
          type="button"
          class="thread-menu__item"
          role="menuitem"
          aria-haspopup="menu"
          @click="openProjects"
        >
          <Folder :size="16" aria-hidden="true" />
          <span>Project</span>
          <ChevronRight :size="16" aria-hidden="true" />
        </button>
      </template>

      <template v-else-if="view === 'projects'">
        <button type="button" class="thread-menu__item thread-menu__item--back" role="menuitem" @click="backToMain">
          <ChevronLeft :size="16" aria-hidden="true" />
          <span>Back</span>
        </button>
        <!-- Many projects scroll; the menu does not grow past the thread head. -->
        <div class="thread-menu__projects">
          <button
            type="button"
            class="thread-menu__item"
            role="menuitemradio"
            :aria-checked="projectId == null"
            @click="chooseProject(null)"
          >
            <span class="thread-menu__name">No project</span>
            <Check v-if="projectId == null" :size="16" aria-hidden="true" />
          </button>
          <button
            v-for="entry in projects.list"
            :key="entry.id"
            type="button"
            class="thread-menu__item"
            role="menuitemradio"
            :aria-checked="entry.id === projectId"
            @click="chooseProject(entry.id)"
          >
            <span class="thread-menu__swatch" :style="{ background: `var(--project-${entry.colour})` }" aria-hidden="true"></span>
            <span class="thread-menu__name">{{ entry.name }}</span>
            <Check v-if="entry.id === projectId" :size="16" aria-hidden="true" />
          </button>
        </div>
        <button
          type="button"
          class="thread-menu__item"
          role="menuitem"
          aria-haspopup="menu"
          @click="openNewProject"
        >
          <Plus :size="16" aria-hidden="true" />
          <span>New project…</span>
        </button>
      </template>

      <template v-else>
        <button type="button" class="thread-menu__item thread-menu__item--back" role="menuitem" @click="backToProjects">
          <ChevronLeft :size="16" aria-hidden="true" />
          <span>Back</span>
        </button>
        <form ref="formRef" class="thread-menu__form" @submit.prevent="createProject">
          <input
            ref="nameRef"
            v-model="name"
            class="thread-menu__field"
            type="text"
            maxlength="40"
            aria-label="Project name"
            placeholder="Project name"
            autocomplete="off"
          />
          <div class="thread-menu__colours" role="radiogroup" aria-label="Colour" @keydown="onColourKeydown">
            <button
              v-for="key in PROJECT_COLOURS"
              :key="key"
              :ref="(el) => collectColourRef(key, el)"
              type="button"
              role="radio"
              class="thread-menu__colour"
              :style="{ background: `var(--project-${key})` }"
              :aria-checked="colour === key"
              :aria-label="colourLabel(key)"
              :tabindex="colour === key ? 0 : -1"
              @click="colour = key"
            ></button>
          </div>
          <p v-if="createError" class="thread-menu__error" role="alert">{{ createError }}</p>
          <button type="submit" class="thread-menu__item" :disabled="!canCreate">Create</button>
        </form>
      </template>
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
// is set apart by the next fill up rather than a border. The cap is what makes
// a long project name ellipsise instead of widening the menu.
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
  max-width: min(280px, 90vw);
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

// A disabled item says so: no hover fill, no pointer.
.thread-menu__item:not(:disabled):hover {
  background: var(--cell);
}

.thread-menu__item:disabled {
  color: var(--muted);
  cursor: default;
}

// A row back is the way out, not another thing to do: quieter than the items.
.thread-menu__item--back {
  color: var(--muted);
}

// The projects scroll in place; the menu's own size does not run away with it.
.thread-menu__projects {
  display: flex;
  flex-direction: column;
  gap: 2px;
  max-height: 240px;
  overflow-y: auto;
}

// The project's colour as a dot beside its name — the same fill its label and
// the feed's group headers wear.
.thread-menu__swatch {
  flex-shrink: 0;
  width: 12px;
  height: 12px;
  border-radius: 50%;
}

.thread-menu__name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}

// The new-project form sits in the menu's column, its controls inset from the
// rows so it reads as one thing rather than a list of them.
.thread-menu__form {
  display: flex;
  flex-direction: column;
  gap: var(--space-sm);
  padding: var(--space-xs) var(--space-sm) var(--space-sm);
}

.thread-menu__field {
  width: 100%;
  font-size: var(--fs-body);
}

.thread-menu__colours {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-xs);
}

.thread-menu__colour {
  width: 20px;
  height: 20px;
  padding: 0;
  border-radius: 50%;
}

// The chosen colour is ringed, so the pick does not rest on the hue alone.
.thread-menu__colour[aria-checked="true"] {
  outline: 2px solid var(--pink-text);
  outline-offset: 2px;
}

.thread-menu__error {
  margin: 0;
  font-size: var(--fs-mono);
  color: var(--deny-text);
}
</style>
