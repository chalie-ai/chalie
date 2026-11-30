<!-- A thread's archive control: archive while it is listed with the rest,
     restore once it is archived. Archiving only files the thread away — its
     work carries on. Its click and keys stop here, so a row it sits on does
     not open. -->
<script setup lang="ts">
import { Archive, RotateCcw } from '@lucide/vue';
import { useSessionStore } from '../../stores/session';

const props = defineProps<{ turnId: number; type: string; archived: boolean }>();

const session = useSessionStore();

function toggle(): void {
  void session.setThreadArchived(props.turnId, props.type, !props.archived);
}
</script>

<template>
  <button
    type="button"
    class="btn-icon archive-btn"
    :aria-label="archived ? 'Restore thread' : 'Archive thread'"
    :title="archived ? 'Restore' : 'Archive'"
    @click.stop="toggle"
    @keydown.enter.stop
    @keydown.space.stop
  >
    <RotateCcw v-if="archived" :size="16" aria-hidden="true" />
    <Archive v-else :size="16" aria-hidden="true" />
  </button>
</template>

<style scoped lang="scss">
.archive-btn {
  flex-shrink: 0;
  width: var(--control-h);
  height: var(--control-h);
  padding: 0;
  border-radius: var(--radius);
}

.archive-btn:hover {
  background: var(--cell);
}
</style>
