<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { Icon } from '@chalie/shared';
import type { Account, AccountInput, CreatedAccount } from '../../api/accounts';
import { accounts } from '../../api/accounts';
import { apiErrorMessage } from '../../api/http';
import AvatarPicker from '../../ui/AvatarPicker.vue';
import BrainModal from '../../ui/BrainModal.vue';

const props = defineProps<{
  modelValue: boolean;
  account: Account | null;
}>();

const emit = defineEmits<{
  (e: 'update:modelValue', value: boolean): void;
  (e: 'created', account: CreatedAccount): void;
  (e: 'saved'): void;
}>();

const modelOpen = computed({
  get: () => props.modelValue,
  set: (open: boolean) => emit('update:modelValue', open),
});

const username = ref('');
const name = ref('');
const gender = ref<string | null>(null);
const dob = ref('');
const avatar = ref('a0');
const avatarBlob = ref<Blob | null>(null);
const error = ref<string | null>(null);
const saving = ref(false);

const title = computed(() => {
  const account = props.account;
  return account ? `Edit ${account.name || account.username}` : 'New account';
});

const userId = computed(() => (props.account ? Number(props.account.id) : null));

watch(
  () => props.modelValue,
  (open) => {
    if (!open) return;
    const account = props.account;
    username.value = account?.username ?? '';
    name.value = account?.name ?? '';
    gender.value = account?.gender ?? null;
    dob.value = account?.dob ?? '';
    avatar.value = account?.avatar ?? `a${Math.floor(Math.random() * 12)}`;
    avatarBlob.value = null;
    error.value = null;
    saving.value = false;
  },
);

function onUpload(blob: Blob): void {
  avatarBlob.value = blob;
}

async function submit(): Promise<void> {
  if (saving.value) return;
  const account = props.account;
  const input: AccountInput = {
    username: username.value.trim(),
    name: name.value.trim() === '' ? null : name.value.trim(),
    gender: gender.value,
    dob: dob.value === '' ? null : dob.value,
    avatar: avatar.value,
  };
  saving.value = true;
  error.value = null;
  try {
    if (account) {
      await accounts.update(account.id, input);
      if (avatarBlob.value) await accounts.uploadAvatar(account.id, avatarBlob.value);
      emit('update:modelValue', false);
      emit('saved');
    } else {
      const created = await accounts.create(input);
      if (avatarBlob.value) await accounts.uploadAvatar(created.id, avatarBlob.value);
      emit('update:modelValue', false);
      emit('created', created);
    }
  } catch (e) {
    error.value = apiErrorMessage(e, 'Could not save the account');
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <BrainModal v-model="modelOpen" size="lg">
    <div class="modal-header">
      <h3>{{ title }}</h3>
      <button type="button" class="btn-close" aria-label="Close" @click="modelOpen = false">
        <Icon name="x" :size="16" />
      </button>
    </div>
    <form @submit.prevent="submit">
      <div class="form-group">
        <label for="accountUsername">Username</label>
        <input id="accountUsername" v-model="username" type="text" autocomplete="off" required />
      </div>
      <div class="form-group">
        <label for="accountName">Name (optional)</label>
        <input id="accountName" v-model="name" type="text" autocomplete="off" />
      </div>
      <div class="form-row">
        <div class="form-group">
          <label for="accountGender">Gender (optional)</label>
          <select id="accountGender" v-model="gender">
            <option :value="null">—</option>
            <option value="male">Male</option>
            <option value="female">Female</option>
          </select>
        </div>
        <div class="form-group">
          <label for="accountDob">Date of birth (optional)</label>
          <input id="accountDob" v-model="dob" type="date" />
        </div>
      </div>
      <div class="form-group">
        <AvatarPicker v-model="avatar" :user-id="userId" @upload="onUpload" />
      </div>
      <p v-if="error" class="form-error" role="alert">{{ error }}</p>
      <div class="form-actions">
        <button type="button" class="btn" @click="modelOpen = false">Cancel</button>
        <button type="submit" class="btn btn-primary" :disabled="saving">
          {{ account ? 'Save' : 'Create' }}
        </button>
      </div>
    </form>
  </BrainModal>
</template>

<style scoped>
.form-row { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-md); }

.form-error {
  margin: 0 0 var(--space-md);
  color: var(--deny-text);
  font-size: var(--fs-body);
}

@media (max-width: 600px) {
  .form-row { grid-template-columns: 1fr; }
}
</style>