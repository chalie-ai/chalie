<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { nextTick, onBeforeUnmount, onMounted, ref } from 'vue';
import { useSessionStore } from '../../stores/session';

const props = defineProps<{ turnId: number; type: string; title: string }>();
const emit = defineEmits<{ close: [] }>();

const session = useSessionStore();

const deleteRef = ref<HTMLButtonElement | null>(null);
const deleting = ref(false);
const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;

function cancel(): void {
  emit('close');
}

function onKeydown(e: KeyboardEvent): void {
  if (e.key !== 'Escape') return;
  e.preventDefault();
  e.stopPropagation();
  cancel();
}

async function confirmDelete(): Promise<void> {
  if (deleting.value) return;
  deleting.value = true;
  await session.deleteThread(props.turnId, props.type);
  deleting.value = false;
  cancel();
}

onMounted(() => {
  window.addEventListener('keydown', onKeydown, true);
  void nextTick(() => deleteRef.value?.focus());
});

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown, true);
  if (opener?.isConnected) opener.focus();
});
</script>

<template>
  <Teleport to="body">
    <div class="delete-thread" @click.self="cancel">
      <div
        class="menu-panel delete-thread__card"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="deleteThreadTitle"
      >
        <header class="delete-thread__head">
          <h2 id="deleteThreadTitle" class="delete-thread__title">Delete thread?</h2>
          <button
            type="button"
            class="btn-icon btn-icon--small delete-thread__close"
            aria-label="Close"
            @click="cancel"
          >
            <Icon name="x" :size="16" />
          </button>
        </header>
        <p class="delete-thread__body">
          “{{ title }}” will be deleted permanently, along with every subagent it spawned.
        </p>
        <div class="delete-thread__actions">
          <button type="button" class="btn" @click="cancel">Cancel</button>
          <button
            ref="deleteRef"
            type="button"
            class="btn btn-danger"
            :disabled="deleting"
            @click="confirmDelete"
          >
            {{ deleting ? 'Deleting…' : 'Delete' }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped lang="scss">
.delete-thread {
  position: fixed;
  inset: 0;
  z-index: 1300;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: var(--space-lg);
  background: var(--backdrop);
}

.delete-thread__card {
  gap: var(--space-sm);
  width: min(400px, 100%);
  padding: var(--space-md);
}

.delete-thread__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-sm);
}

.delete-thread__title {
  margin: 0;
  font-size: var(--fs-title);
  font-weight: 600;
  line-height: 1.2;
}

.delete-thread__close {
  border-radius: var(--radius);
}

.delete-thread__body {
  margin: 0;
  font-size: var(--fs-body);
  line-height: 1.5;
  color: var(--muted);
  overflow-wrap: break-word;
}

.delete-thread__actions {
  display: flex;
  justify-content: flex-end;
  gap: var(--space-sm);
  margin-top: var(--space-xs);
}

[data-theme="light"] .delete-thread__actions .btn {
  background: transparent;
}

[data-theme="light"] .delete-thread__actions .btn:hover:not(:disabled) {
  background: var(--cell);
}

[data-theme="light"] .delete-thread__actions .btn-danger:hover:not(:disabled) {
  background: var(--deny);
}
</style>
