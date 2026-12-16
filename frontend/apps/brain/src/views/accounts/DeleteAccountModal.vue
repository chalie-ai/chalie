<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { Icon } from '@chalie/shared';
import type { Account } from '../../api/accounts';
import { accounts } from '../../api/accounts';
import { apiErrorMessage } from '../../api/http';
import BrainModal from '../../ui/BrainModal.vue';

const props = defineProps<{
  modelValue: boolean;
  account: Account | null;
}>();

const emit = defineEmits<{
  (e: 'update:modelValue', value: boolean): void;
  (e: 'deleted'): void;
}>();

const modelOpen = computed({
  get: () => props.modelValue,
  set: (open: boolean) => emit('update:modelValue', open),
});

const confirmText = ref('');
const error = ref<string | null>(null);
const removing = ref(false);

const displayName = computed(() => {
  const account = props.account;
  return account ? account.name || account.username : '';
});

const canConfirm = computed(
  () => props.account !== null && confirmText.value === props.account.username,
);

watch(
  () => props.modelValue,
  (open) => {
    if (!open) return;
    confirmText.value = '';
    error.value = null;
    removing.value = false;
  },
);

async function submit(): Promise<void> {
  const account = props.account;
  if (!account || !canConfirm.value || removing.value) return;
  removing.value = true;
  error.value = null;
  try {
    await accounts.remove(account.id);
    emit('update:modelValue', false);
    emit('deleted');
  } catch (e) {
    error.value = apiErrorMessage(e, 'Could not delete the account');
  } finally {
    removing.value = false;
  }
}
</script>

<template>
  <BrainModal v-model="modelOpen" size="sm">
    <template v-if="account">
      <div class="modal-header">
        <h3>Delete {{ displayName }}?</h3>
        <button type="button" class="btn-close" aria-label="Close" @click="modelOpen = false">
          <Icon name="x" :size="16" />
        </button>
      </div>
      <p class="modal-desc">
        This deletes {{ displayName }}'s threads, memories, lists, schedules and connections.
        It can't be undone.
      </p>
      <form @submit.prevent="submit">
        <div class="form-group">
          <label for="deleteAccountConfirm">Type {{ account.username }} to confirm</label>
          <input
            id="deleteAccountConfirm"
            v-model="confirmText"
            type="text"
            autocomplete="off"
          />
        </div>
        <p v-if="error" class="form-error" role="alert">{{ error }}</p>
        <div class="form-actions">
          <button type="button" class="btn" @click="modelOpen = false">Cancel</button>
          <button type="submit" class="btn btn-danger" :disabled="!canConfirm || removing">
            Delete account
          </button>
        </div>
      </form>
    </template>
  </BrainModal>
</template>

<style scoped>
.form-error {
  margin: 0 0 var(--space-md);
  color: var(--deny-text);
  font-size: var(--fs-body);
}
</style>