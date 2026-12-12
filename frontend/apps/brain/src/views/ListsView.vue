<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed, reactive, ref } from 'vue';
import type { List, ListItem } from '../api/lists';
import { lists as listsApi } from '../api/lists';
import { useToast } from '../composables/useToast';
import { useBrainAction } from '../composables/useBrainAction';
import { useConfirm } from '../composables/useConfirm';
import { useBrainResource } from '../composables/useBrainResource';
import BrainModal from '../ui/BrainModal.vue';
import { HttpError, LoadingSkeleton } from '@chalie/shared';

const { show: showToast } = useToast();
const { run } = useBrainAction();
const { confirm } = useConfirm();

const {
  data: listsData,
  loading,
  reload: load,
} = useBrainResource(async () => await listsApi.list(), {
  initial: [] as List[],
  failMsg: 'Failed to load lists',
});

const expanded = reactive<Record<string, boolean>>({});

const showNew = ref(false);
const newListName = ref('');
const showRename = ref(false);
const renameName = ref('');
const renameId = ref<string | number | null>(null);

function counts(list: List): { done: number; total: number } {
  const items = list.items ?? [];
  const done = list.items ? items.filter((i) => i.checked).length : (list.checked_count ?? 0);
  const total = list.items ? items.length : (list.item_count ?? 0);
  return { done, total };
}

const decoratedLists = computed(() => listsData.value.map((list) => ({ list, c: counts(list) })));

async function fetchListDetail(list: List): Promise<void> {
  try {
    list.items = await listsApi.items(list.id);
  } catch {
    showToast('Failed to load list items', 'error');
  }
}

function toggle(list: List): void {
  const id = String(list.id);
  expanded[id] = !expanded[id];
  if (expanded[id]) void fetchListDetail(list);
}

async function toggleItem(list: List, item: ListItem, checked: boolean): Promise<void> {
  const { ok } = await run(() => listsApi.toggleItem(list.id, item.id, checked), {
    failMsg: 'Failed to update item',
    networkMsg: 'Failed to update item',
  });
  if (ok) item.checked = checked;
}

function onAddKey(e: KeyboardEvent, list: List): void {
  const input = e.target as HTMLInputElement;
  const value = input.value.trim();
  if (value) {
    void addItem(list, value);
    input.value = '';
  }
}

async function addItem(list: List, text: string): Promise<void> {
  try {
    await listsApi.addItem(list.id, text);
    await fetchListDetail(list);
  } catch (e) {
    if (!(e instanceof HttpError)) showToast('Failed to add item', 'error');
  }
}

function openRename(list: List): void {
  renameId.value = list.id;
  renameName.value = list.name;
  showRename.value = true;
}

async function createList(): Promise<void> {
  const { ok } = await run(() => listsApi.create(newListName.value.trim()), {
    success: 'List created',
    failMsg: 'Failed to create list',
  });
  if (ok) {
    showNew.value = false;
    await load();
  }
}

async function renameList(): Promise<void> {
  const id = renameId.value;
  if (id == null) return;
  const { ok } = await run(() => listsApi.rename(id, renameName.value.trim()), {
    success: 'List renamed',
    failMsg: 'Failed to rename',
  });
  if (ok) {
    showRename.value = false;
    await load();
  }
}

async function deleteList(list: List): Promise<void> {
  const ok = await confirm({
    title: 'Delete List',
    desc: 'Delete "' + list.name + '"?',
    confirmLabel: 'Delete',
    confirmClass: 'btn-danger',
  });
  if (!ok) return;
  const { ok: done } = await run(() => listsApi.delete(list.id), {
    success: 'List deleted',
    failMsg: 'Delete failed',
  });
  if (done) await load();
}
</script>

<template>
  <div class="panel-header">
    <h2>Lists</h2>
    <button
      type="button"
      class="add-btn"
      aria-label="Add list"
      title="Add list"
      @click="
        showNew = true;
        newListName = '';
      "
    >
      <Icon name="plus" :size="16" />
    </button>
  </div>

  <LoadingSkeleton v-if="loading" class="loading" :rows="4" />

  <div v-else-if="listsData.length === 0" class="empty-state">
    <div class="empty-icon">
      <Icon name="list" :size="40" />
    </div>
    <h3>No lists</h3>
    <p>Create your first list to get started.</p>
  </div>

  <template v-else>
    <div v-for="{ list, c } in decoratedLists" :key="list.id" class="list-card">
      <div class="list-card-header">
        <button
          type="button"
          class="list-card-title"
          :aria-expanded="!!expanded[String(list.id)]"
          @click="toggle(list)"
        >
          <span class="list-chev">
            <Icon :name="expanded[String(list.id)] ? 'chevron-down' : 'chevron-right'" :size="16" />
          </span>
          <span>{{ list.name }}</span>
          <span class="list-count">{{ c.done }}/{{ c.total }}</span>
        </button>
        <div class="list-card-actions row-actions">
          <button
            type="button"
            class="icon-btn"
            aria-label="Rename"
            title="Rename"
            @click="openRename(list)"
          >
            <Icon name="pencil" :size="16" />
          </button>
          <button
            type="button"
            class="icon-btn icon-btn--danger"
            aria-label="Delete"
            title="Delete"
            @click="deleteList(list)"
          >
            <Icon name="trash-2" :size="16" />
          </button>
        </div>
      </div>

      <div v-if="expanded[String(list.id)]" class="list-items">
        <label v-for="item in list.items ?? []" :key="item.id" class="list-item">
          <input
            type="checkbox"
            :checked="item.checked"
            @change="toggleItem(list, item, ($event.target as HTMLInputElement).checked)"
          />
          <span :class="{ done: item.checked }">{{ item.content }}</span>
        </label>
        <div class="list-add-row">
          <input
            type="text"
            class="list-add-input"
            placeholder="Add item…"
            aria-label="Add item…"
            maxlength="300"
            @keydown.enter="onAddKey($event, list)"
          />
        </div>
      </div>
    </div>
  </template>

  <BrainModal v-model="showNew" size="sm">
    <div class="modal-header">
      <h3>New List</h3>
      <button class="btn-close" @click="showNew = false">
        <Icon name="x" :size="16" />
      </button>
    </div>
    <form @submit.prevent="createList">
      <div class="form-group">
        <label for="newListName">List Name</label>
        <input
          id="newListName"
          v-model="newListName"
          type="text"
          maxlength="200"
          placeholder="e.g. Shopping List"
          required
        />
      </div>
      <div class="form-actions">
        <button type="button" class="btn" @click="showNew = false">Cancel</button>
        <button type="submit" class="btn btn-primary">Create</button>
      </div>
    </form>
  </BrainModal>

  <BrainModal v-model="showRename" size="sm">
    <div class="modal-header">
      <h3>Rename List</h3>
      <button class="btn-close" @click="showRename = false">
        <Icon name="x" :size="16" />
      </button>
    </div>
    <form @submit.prevent="renameList">
      <div class="form-group">
        <label for="renameInput">New Name</label>
        <input id="renameInput" v-model="renameName" type="text" maxlength="200" required />
      </div>
      <div class="form-actions">
        <button type="button" class="btn" @click="showRename = false">Cancel</button>
        <button type="submit" class="btn btn-primary">Rename</button>
      </div>
    </form>
  </BrainModal>
</template>
