<script setup lang="ts">
import type { IconName } from '@chalie/shared';
import { ConfigType, Icon } from '@chalie/shared';
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useSessionStore } from '../../stores/session';
import { useProjectsStore } from '../../stores/projects';
import { PROJECT_COLOURS } from '../../api/projects';
import { isTurnWorking } from '../../utils/turnDom';
import DeleteThreadDialog from './DeleteThreadDialog.vue';

const props = withDefaults(
  defineProps<{
    turnId: number;
    type: string;
    archived: boolean;
    projectId: number | null;
    title?: string;
    triggerIcon?: IconName;
  }>(),
  { title: 'Thread', triggerIcon: 'menu' },
);

const emit = defineEmits<{ rename: [] }>();

const session = useSessionStore();
const projects = useProjectsStore();

const wrapRef = ref<HTMLElement | null>(null);
const triggerRef = ref<HTMLButtonElement | null>(null);
const menuRef = ref<HTMLElement | null>(null);
const projectItemRef = ref<HTMLButtonElement | null>(null);
const formRef = ref<HTMLFormElement | null>(null);
const nameRef = ref<HTMLInputElement | null>(null);
const menuOpen = ref(false);
const working = ref(false);
const confirming = ref(false);

const view = ref<'main' | 'projects' | 'new'>('main');

const ITEM_SELECTOR = '[role^="menuitem"]:not(:disabled)';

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
  view.value = 'main';
  menuOpen.value = true;
  void projects.load();
  focusFirstItem();
}

function onMenuKeydown(e: KeyboardEvent): void {
  if (e.key === 'Escape') {
    e.stopPropagation();
    closeMenu();
    triggerRef.value?.focus();
    return;
  }
  if (chooseShortcutKey(e)) return;
  if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
  if (formRef.value?.contains(document.activeElement)) return;
  e.preventDefault();
  const items = Array.from(menuRef.value?.querySelectorAll<HTMLElement>(ITEM_SELECTOR) ?? []);
  const at = items.indexOf(document.activeElement as HTMLElement);
  const step = e.key === 'ArrowDown' ? 1 : -1;
  items[(at + step + items.length) % items.length]?.focus();
}

function chooseShortcutKey(e: KeyboardEvent): boolean {
  if (e.metaKey || e.ctrlKey || e.altKey) return false;
  if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return false;
  const item = menuRef.value?.querySelector<HTMLButtonElement>(`[data-menu-key="${e.key.toLowerCase()}"]:not(:disabled)`);
  if (!item) return false;
  e.preventDefault();
  item.click();
  return true;
}

function chooseArchive(): void {
  closeMenu();
  void session.setThreadArchived(props.turnId, props.type, !props.archived);
}

function chooseFork(): void {
  closeMenu();
  void session.forkThread(props.turnId, props.type);
}

function chooseDelete(): void {
  closeMenu();
  confirming.value = true;
}

function chooseRename(): void {
  closeMenu();
  emit('rename');
}

function openProjects(): void {
  view.value = 'projects';
  focusFirstItem();
}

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

function chooseProject(projectId: number | null): void {
  closeMenu();
  triggerRef.value?.focus();
  if (projectId === props.projectId) return;
  void session.setThreadProject(props.turnId, props.type, projectId);
}

const name = ref('');
const colour = ref<string>(PROJECT_COLOURS[0]);
const createError = ref('');
const creating = ref(false);
const canCreate = computed(() => name.value.trim() !== '' && !creating.value);

watch(name, () => {
  createError.value = '';
});

const colourLabel = (key: string): string => key.charAt(0).toUpperCase() + key.slice(1);

const colourRefs = new Map<string, HTMLButtonElement>();
function collectColourRef(key: string, el: unknown): void {
  if (el instanceof HTMLButtonElement) colourRefs.set(key, el);
  else colourRefs.delete(key);
}

function onColourKeydown(e: KeyboardEvent): void {
  if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
  e.preventDefault();
  const keys: readonly string[] = PROJECT_COLOURS;
  const at = keys.indexOf(colour.value);
  const step = e.key === 'ArrowLeft' ? -1 : 1;
  colour.value = keys[(at + step + keys.length) % keys.length];
  void nextTick(() => colourRefs.get(colour.value)?.focus());
}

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
      draggable="false"
      @click.stop="toggleMenu"
    >
      <Icon :name="triggerIcon" :size="16" />
    </button>

    <div
      v-if="menuOpen"
      ref="menuRef"
      class="menu-panel thread-menu__menu"
      role="menu"
      aria-label="Thread options"
      @click.stop
      @keydown="onMenuKeydown"
    >
      <template v-if="view === 'main'">
        <button
          v-if="!archived"
          type="button"
          class="menu-item thread-menu__item"
          role="menuitem"
          data-menu-key="r"
          @click="chooseRename"
        >
          <Icon name="pencil" :size="16" />
          <span class="thread-menu__label">Rename</span>
          <span class="thread-menu__key" aria-hidden="true">R</span>
        </button>
        <button
          v-if="archived || type !== ConfigType.SCHEDULED"
          type="button"
          class="menu-item thread-menu__item"
          role="menuitem"
          data-menu-key="a"
          :disabled="!archived && working"
          :title="!archived && working ? 'Archive once it finishes' : undefined"
          @click="chooseArchive"
        >
          <Icon v-if="archived" name="rotate-ccw" :size="16" />
          <Icon v-else name="archive" :size="16" />
          <span class="thread-menu__label">{{ archived ? 'Restore' : 'Archive' }}</span>
          <span class="thread-menu__key" aria-hidden="true">A</span>
        </button>
        <button
          v-if="!archived"
          ref="projectItemRef"
          type="button"
          class="menu-item thread-menu__item"
          role="menuitem"
          aria-haspopup="menu"
          @click="openProjects"
        >
          <Icon name="folder" :size="16" />
          <span class="thread-menu__label">Project</span>
          <Icon name="chevron-right" :size="16" />
        </button>
        <button
          type="button"
          class="menu-item thread-menu__item"
          role="menuitem"
          data-menu-key="f"
          :disabled="working"
          :title="working ? 'Fork once it finishes' : undefined"
          @click="chooseFork"
        >
          <Icon name="git-fork" :size="16" />
          <span class="thread-menu__label">Fork</span>
          <span class="thread-menu__key" aria-hidden="true">F</span>
        </button>
        <div class="thread-menu__divider" role="separator"></div>
        <button
          type="button"
          class="menu-item thread-menu__item thread-menu__item--danger"
          role="menuitem"
          data-menu-key="d"
          :disabled="!archived && working"
          :title="!archived && working ? 'Delete once it finishes' : undefined"
          @click="chooseDelete"
        >
          <Icon name="trash-2" :size="16" />
          <span class="thread-menu__label">Delete</span>
          <span class="thread-menu__key" aria-hidden="true">D</span>
        </button>
      </template>

      <template v-else-if="view === 'projects'">
        <button type="button" class="menu-item thread-menu__item thread-menu__item--back" role="menuitem" @click="backToMain">
          <Icon name="chevron-left" :size="16" />
          <span>Back</span>
        </button>
        <div class="thread-menu__projects">
          <button
            type="button"
            class="menu-item thread-menu__item"
            role="menuitemradio"
            :aria-checked="projectId == null"
            @click="chooseProject(null)"
          >
            <span class="thread-menu__name">No project</span>
            <Icon v-if="projectId == null" name="check" :size="16" />
          </button>
          <button
            v-for="entry in projects.list"
            :key="entry.id"
            type="button"
            class="menu-item thread-menu__item"
            role="menuitemradio"
            :aria-checked="entry.id === projectId"
            @click="chooseProject(entry.id)"
          >
            <span class="thread-menu__swatch" :style="{ background: `var(--project-${entry.colour})` }" aria-hidden="true"></span>
            <span class="thread-menu__name">{{ entry.name }}</span>
            <Icon v-if="entry.id === projectId" name="check" :size="16" />
          </button>
        </div>
        <button
          type="button"
          class="menu-item thread-menu__item"
          role="menuitem"
          aria-haspopup="menu"
          @click="openNewProject"
        >
          <Icon name="plus" :size="16" />
          <span>New project…</span>
        </button>
      </template>

      <template v-else>
        <button type="button" class="menu-item thread-menu__item thread-menu__item--back" role="menuitem" @click="backToProjects">
          <Icon name="chevron-left" :size="16" />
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
          <button type="submit" class="menu-item thread-menu__item" :disabled="!canCreate">Create</button>
        </form>
      </template>
    </div>

    <DeleteThreadDialog
      v-if="confirming"
      :turn-id="turnId"
      :type="type"
      :title="title"
      @close="confirming = false"
    />
  </div>
</template>

<style scoped lang="scss">
.thread-menu {
  position: relative;
  flex-shrink: 0;
}

.thread-menu__trigger {
  width: var(--control-h);
  height: var(--control-h);
  padding: 0;
  border-radius: var(--radius);
}

.thread-menu__trigger:hover {
  background: var(--cell);
}

.thread-menu__menu {
  position: absolute;
  top: 100%;
  right: 0;
  z-index: 200;
  margin-top: 6px;
  min-width: 168px;
  max-width: min(280px, 90vw);
}

.thread-menu__item:disabled {
  color: var(--muted);
  cursor: default;
}

.thread-menu__item--back {
  color: var(--muted);
}

.thread-menu__item--danger {
  color: var(--deny-text);
}

.thread-menu__item--danger:hover:not(:disabled) {
  background: var(--deny);
  color: var(--on-pink);
}

.thread-menu__item--danger:disabled {
  color: var(--muted);
}

.thread-menu__label {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}

.thread-menu__key {
  flex-shrink: 0;
  margin-left: var(--space-md);
  color: var(--muted);
  font-size: var(--fs-mono);
}

.thread-menu__divider {
  height: 1px;
  margin: var(--space-xs) 0;
  background: var(--line);
}

.thread-menu__projects {
  display: flex;
  flex-direction: column;
  gap: 2px;
  max-height: 240px;
  overflow-y: auto;
}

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
