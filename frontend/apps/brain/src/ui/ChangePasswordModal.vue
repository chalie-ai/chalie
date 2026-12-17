<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { Icon } from '@chalie/shared';
import { apiErrorMessage } from '../api/http';
import { profile } from '../api/profile';
import BrainModal from './BrainModal.vue';
import PasswordInput from './PasswordInput.vue';

const props = defineProps<{
  modelValue: boolean;
}>();

const emit = defineEmits<{
  (e: 'update:modelValue', value: boolean): void;
}>();

const modelOpen = computed({
  get: () => props.modelValue,
  set: (open: boolean) => emit('update:modelValue', open),
});

const currentPassword = ref('');
const newPassword = ref('');
const error = ref<string | null>(null);
const saving = ref(false);

watch(
  () => props.modelValue,
  (open) => {
    if (!open) return;
    currentPassword.value = '';
    newPassword.value = '';
    error.value = null;
    saving.value = false;
  },
);

async function submit(): Promise<void> {
  if (saving.value) return;
  saving.value = true;
  error.value = null;
  try {
    await profile.changePassword(currentPassword.value, newPassword.value);
    currentPassword.value = '';
    newPassword.value = '';
    modelOpen.value = false;
  } catch (e) {
    error.value = apiErrorMessage(e, 'Could not change the password');
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <BrainModal v-model="modelOpen" size="sm">
    <div class="modal-header">
      <h3>Change password</h3>
      <button type="button" class="btn-close" aria-label="Close" @click="modelOpen = false">
        <Icon name="x" :size="16" />
      </button>
    </div>
    <form @submit.prevent="submit">
      <div class="form-group">
        <label for="changePasswordCurrent">Current password</label>
        <PasswordInput
          id="changePasswordCurrent"
          v-model="currentPassword"
          autocomplete="current-password"
        />
      </div>
      <div class="form-group">
        <label for="changePasswordNew">New password</label>
        <PasswordInput id="changePasswordNew" v-model="newPassword" autocomplete="new-password" />
      </div>
      <p v-if="error" class="form-alert" role="alert">{{ error }}</p>
      <div class="form-actions">
        <button type="button" class="btn" @click="modelOpen = false">Cancel</button>
        <button type="submit" class="btn btn-primary" :disabled="saving">
          <Icon v-if="saving" name="loader-circle" :size="16" class="spinning" />
          Save
        </button>
      </div>
    </form>
  </BrainModal>
</template>