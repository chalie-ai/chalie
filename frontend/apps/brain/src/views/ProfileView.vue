<script setup lang="ts">
import { Icon, LoadingSkeleton, useAccountStore, useThemeStore } from '@chalie/shared';
import type { ThemePreference } from '@chalie/shared';
import { computed, ref, watch } from 'vue';
import { RouterLink, useRoute, useRouter } from 'vue-router';
import type { Account, AccountInput } from '../api/accounts';
import { accounts } from '../api/accounts';
import { apiErrorMessage } from '../api/http';
import type { ProfileDetails } from '../api/profile';
import { profile } from '../api/profile';
import type { Provider } from '../api/providers';
import { providers } from '../api/providers';
import { useConfirm } from '../composables/useConfirm';
import AvatarPicker from '../ui/AvatarPicker.vue';
import ChangePasswordModal from '../ui/ChangePasswordModal.vue';
import DateOfBirthInput from '../ui/DateOfBirthInput.vue';
import PasswordModal, { openPasswordModal } from '../ui/PasswordModal.vue';
import ToggleSwitch from '../ui/ToggleSwitch.vue';
import DeleteAccountModal from './accounts/DeleteAccountModal.vue';

type ProfileInput = AccountInput & { theme?: ThemePreference };

interface ProfileAccount extends Account {
  theme?: ThemePreference;
}

interface AccountSource {
  canManage: boolean;
  canChangePassword: boolean;
  load(): Promise<ProfileAccount>;
  save(input: ProfileInput): Promise<ProfileAccount>;
  uploadAvatar(blob: Blob): Promise<ProfileAccount>;
  submit(input: ProfileInput): Promise<ProfileAccount>;
}

const route = useRoute();
const router = useRouter();
const accountStore = useAccountStore();
const themeStore = useThemeStore();
const { confirm } = useConfirm();

const mode = computed(() => {
  if (route.name === 'account') return 'member';
  if (route.name === 'account-new') return 'new';
  return 'self';
});

const account = ref<ProfileAccount | null>(null);
const loading = ref(true);
const loadError = ref<string | null>(null);
const actionError = ref<string | null>(null);

const avatar = ref('a0');
const avatarError = ref<string | null>(null);

const name = ref('');
const gender = ref<string | null>(null);
const dob = ref('');
const username = ref('');
const theme = ref<ThemePreference>('system');
const saving = ref(false);
const aboutError = ref<string | null>(null);

const heldAvatar = ref<Blob | null>(null);
const showPasswordModal = ref(false);
const showDelete = ref(false);

const providerList = ref<Provider[]>([]);
const providerError = ref<string | null>(null);
const providerSaving = ref(false);

function emptyAccount(): Account {
  return {
    id: 0,
    username: '',
    name: null,
    gender: null,
    dob: null,
    avatar: `a${Math.floor(Math.random() * 12)}`,
    uploaded_avatars: [],
    active: true,
    is_master: false,
    provider_ids: [],
    created_at: null,
  };
}

function toAccount(d: ProfileDetails): Account {
  return { ...d, provider_ids: [], active: true, created_at: null };
}

function selfSource(): AccountSource {
  const save = async (input: ProfileInput): Promise<Account> =>
    toAccount(await profile.update(input));
  return {
    canManage: false,
    canChangePassword: true,
    load: async () => toAccount(await profile.details()),
    save,
    uploadAvatar: async (blob: Blob): Promise<Account> => {
      const { avatar: token } = await profile.uploadAvatar(blob);
      const current = account.value ?? emptyAccount();
      return { ...current, avatar: token, uploaded_avatars: [token, ...current.uploaded_avatars] };
    },
    submit: save,
  };
}

function memberSource(id: string): AccountSource {
  const save = (input: AccountInput): Promise<Account> => accounts.update(id, input);
  return {
    canManage: true,
    canChangePassword: true,
    load: () => accounts.get(id),
    save,
    uploadAvatar: async (blob: Blob): Promise<Account> => {
      await accounts.uploadAvatar(id, blob);
      return accounts.get(id);
    },
    submit: save,
  };
}

function newSource(): AccountSource {
  return {
    canManage: false,
    canChangePassword: false,
    load: async () => emptyAccount(),
    save: async (input: AccountInput): Promise<Account> => {
      heldAvatar.value = null;
      const current = account.value ?? emptyAccount();
      return {
        ...current,
        username: input.username,
        name: input.name,
        gender: input.gender,
        dob: input.dob,
        avatar: input.avatar ?? current.avatar,
      };
    },
    uploadAvatar: async (blob: Blob): Promise<Account> => {
      heldAvatar.value = blob;
      return account.value ?? emptyAccount();
    },
    submit: async (input: AccountInput): Promise<Account> => {
      const created = await accounts.create(input);
      const held = heldAvatar.value;
      if (held !== null) await accounts.uploadAvatar(created.id, held);
      heldAvatar.value = null;
      openPasswordModal(created, created.password, true);
      router.replace({ name: 'account', params: { id: created.id } });
      return created;
    },
  };
}

const source = computed<AccountSource>(() => {
  if (mode.value === 'new') return newSource();
  if (mode.value === 'member') return memberSource(String(route.params.id ?? ''));
  return selfSource();
});

const headerTitle = computed(() => {
  if (mode.value === 'new') return 'New account';
  if (mode.value === 'member') {
    const current = account.value;
    return current !== null ? current.name || current.username : '';
  }
  return 'Profile';
});

function applyAccount(a: ProfileAccount): void {
  account.value = a;
  avatar.value = a.avatar;
  name.value = a.name ?? '';
  gender.value = a.gender;
  dob.value = a.dob ?? '';
  username.value = a.username;
  theme.value = a.theme ?? 'system';
  if (mode.value === 'self') {
    accountStore.setAccount({
      id: Number(a.id),
      username: a.username,
      name: a.name,
      avatar: a.avatar,
      is_master: a.is_master,
      theme: theme.value,
    });
  }
}

async function init(): Promise<void> {
  loading.value = true;
  loadError.value = null;
  actionError.value = null;
  avatarError.value = null;
  aboutError.value = null;
  heldAvatar.value = null;
  providerList.value = [];
  providerError.value = null;
  providerSaving.value = false;
  showPasswordModal.value = false;
  showDelete.value = false;
  try {
    applyAccount(await source.value.load());
    if (mode.value === 'member') {
      try {
        providerList.value = await providers.list();
      } catch (e) {
        providerError.value = apiErrorMessage(e, 'Failed to load the providers');
      }
    }
  } catch (e) {
    loadError.value = apiErrorMessage(e, 'Failed to load the profile');
  } finally {
    loading.value = false;
  }
}

watch([() => route.name, () => route.params.id], init, { immediate: true });

async function onPickAvatar(preset: string): Promise<void> {
  const current = account.value;
  if (current === null) return;
  avatar.value = preset;
  avatarError.value = null;
  try {
    applyAccount(
      await source.value.save({
        username: current.username,
        name: current.name,
        gender: current.gender,
        dob: current.dob,
        avatar: preset,
      }),
    );
  } catch (e) {
    avatarError.value = apiErrorMessage(e, 'Could not change the avatar');
  }
}

async function onUploadAvatar(blob: Blob): Promise<void> {
  avatarError.value = null;
  try {
    applyAccount(await source.value.uploadAvatar(blob));
  } catch (e) {
    avatarError.value = apiErrorMessage(e, 'Could not upload the avatar');
  }
}

async function saveAbout(): Promise<void> {
  if (saving.value) return;
  const trimmedUsername = username.value.trim();
  if (trimmedUsername === '') {
    aboutError.value = 'Username is required';
    return;
  }
  saving.value = true;
  aboutError.value = null;
  try {
    const trimmed = name.value.trim();
    const input: ProfileInput = {
      username: trimmedUsername,
      name: trimmed === '' ? null : trimmed,
      gender: gender.value,
      dob: dob.value === '' ? null : dob.value,
      avatar: avatar.value,
    };
    if (mode.value === 'self') input.theme = theme.value;
    applyAccount(await source.value.submit(input));
    if (mode.value === 'self') themeStore.apply(theme.value);
  } catch (e) {
    aboutError.value = apiErrorMessage(e, 'Could not save your details');
  } finally {
    saving.value = false;
  }
}

async function changeMemberPassword(): Promise<void> {
  const current = account.value;
  if (current === null) return;
  const displayName = current.name || current.username;
  const ok = await confirm({
    title: 'Change Password',
    desc: `Make a new password for ${displayName}? ${displayName} is signed out on every device.`,
    confirmLabel: 'Change password',
  });
  if (!ok) return;
  actionError.value = null;
  try {
    const { password } = await accounts.newPassword(current.id);
    openPasswordModal(current, password, false);
  } catch (e) {
    actionError.value = apiErrorMessage(e, 'Could not change the password');
  }
}

async function deactivate(): Promise<void> {
  const current = account.value;
  if (current === null) return;
  const displayName = current.name || current.username;
  const ok = await confirm({
    title: 'Deactivate Account',
    desc: `${displayName} is signed out everywhere and can't sign in until you reactivate the account. Their schedules pause.`,
    confirmLabel: 'Deactivate',
    confirmClass: 'btn-danger',
  });
  if (!ok) return;
  actionError.value = null;
  try {
    await accounts.deactivate(current.id);
    applyAccount(await accounts.get(current.id));
  } catch (e) {
    actionError.value = apiErrorMessage(e, 'Could not deactivate the account');
  }
}

async function reactivate(): Promise<void> {
  const current = account.value;
  if (current === null) return;
  actionError.value = null;
  try {
    await accounts.reactivate(current.id);
    applyAccount(await accounts.get(current.id));
  } catch (e) {
    actionError.value = apiErrorMessage(e, 'Could not reactivate the account');
  }
}

function onChangePassword(): void {
  if (source.value.canManage) {
    void changeMemberPassword();
  } else {
    showPasswordModal.value = true;
  }
}

function onAccountDeleted(): void {
  router.push('/accounts');
}

function providerOn(id: number): boolean {
  const current = account.value;
  return current !== null && current.provider_ids.includes(id);
}

function providerDisabled(id: number): boolean {
  const current = account.value;
  if (current === null || providerSaving.value) return true;
  return providerOn(id) && current.provider_ids.length <= 1;
}

async function toggleProvider(p: Provider, enabled: boolean): Promise<void> {
  const current = account.value;
  if (current === null || providerSaving.value) return;
  providerError.value = null;
  const previous = current.provider_ids;
  const next = enabled ? [...previous, p.id] : previous.filter((pid) => pid !== p.id);
  providerSaving.value = true;
  account.value = { ...current, provider_ids: next };
  try {
    account.value = await accounts.setProviders(current.id, next);
  } catch (e) {
    account.value = { ...current, provider_ids: previous };
    providerError.value = apiErrorMessage(e, 'Could not update the providers');
  } finally {
    providerSaving.value = false;
  }
}
</script>

<template>
  <div class="profile-page">
    <RouterLink v-if="mode === 'member' || mode === 'new'" class="back-link" :to="{ name: 'accounts' }">
      <Icon name="chevron-left" :size="16" /> Accounts
    </RouterLink>
    <div class="panel-header">
      <h2>{{ headerTitle }}</h2>
      <div v-if="source.canManage && account !== null" class="panel-header-actions">
        <button v-if="account.active" type="button" class="btn" @click="deactivate">
          Deactivate
        </button>
        <button v-else type="button" class="btn" @click="reactivate">Reactivate</button>
        <button type="button" class="btn btn-danger" @click="showDelete = true">
          Delete account
        </button>
      </div>
    </div>

    <p v-if="actionError" class="form-alert" role="alert">{{ actionError }}</p>

    <p v-if="loadError" class="form-alert" role="alert">{{ loadError }}</p>

    <LoadingSkeleton v-else-if="loading" class="loading" :rows="4" />

    <template v-else-if="account !== null">
      <h3 class="section-head">Avatar</h3>
      <AvatarPicker
        :model-value="avatar"
        :uploaded="account.uploaded_avatars"
        :user-id="Number(account.id)"
        @update:model-value="onPickAvatar"
        @upload="onUploadAvatar"
      />
      <p v-if="avatarError" class="form-alert" role="alert">{{ avatarError }}</p>

      <h3 class="section-head">About you</h3>
      <div class="form-group">
        <label for="profileUsername">Username</label>
        <input id="profileUsername" v-model="username" type="text" autocomplete="off" required />
      </div>
      <div class="form-group">
        <label for="profileName">Name (optional)</label>
        <input id="profileName" v-model="name" type="text" autocomplete="off" />
      </div>
      <div class="form-row">
        <div class="form-group">
          <label for="profileGender">Gender (optional)</label>
          <select id="profileGender" v-model="gender">
            <option :value="null">—</option>
            <option value="male">Male</option>
            <option value="female">Female</option>
          </select>
        </div>
        <div class="form-group">
          <label for="profileDob">Date of birth (optional)</label>
          <DateOfBirthInput id="profileDob" v-model="dob" />
        </div>
      </div>
      <div v-if="mode === 'self'" class="form-group">
        <label for="profileTheme">Theme</label>
        <select id="profileTheme" v-model="theme">
          <option value="system">System</option>
          <option value="light">Light</option>
          <option value="dark">Dark</option>
        </select>
      </div>
      <div class="profile-actions">
        <button type="button" class="btn btn-primary" :disabled="saving" @click="saveAbout">
          <Icon v-if="saving" name="loader-circle" :size="16" class="spinning" />
          Save
        </button>
        <button
          v-if="source.canChangePassword"
          type="button"
          class="btn"
          @click="onChangePassword"
        >
          Change password
        </button>
      </div>
      <p v-if="aboutError" class="form-alert" role="alert">{{ aboutError }}</p>

      <template v-if="source.canManage">
        <h3 class="section-head">Providers</h3>
        <p v-if="providerList.length === 0 && providerError === null" class="form-hint">
          No providers configured.
        </p>
        <div v-for="p in providerList" :key="p.id" class="provider-access-row">
          <div class="provider-access-info">
            <div class="provider-name">{{ p.name }}</div>
            <div class="provider-meta">{{ p.model || p.platform }}</div>
          </div>
          <ToggleSwitch
            :model-value="providerOn(p.id)"
            :disabled="providerDisabled(p.id)"
            @update:model-value="toggleProvider(p, $event)"
          />
        </div>
        <p v-if="providerError" class="form-alert" role="alert">{{ providerError }}</p>
      </template>
    </template>

    <ChangePasswordModal v-model="showPasswordModal" />

    <PasswordModal />

    <DeleteAccountModal v-model="showDelete" :account="account" @deleted="onAccountDeleted" />
  </div>
</template>

<style scoped>
.profile-page { max-width: 560px; }

.back-link {
  display: inline-flex;
  align-items: center;
  gap: var(--space-xs);
  margin-bottom: var(--space-sm);
  color: var(--muted);
  font: 400 var(--fs-body)/1.3 var(--font-ui);
  text-decoration: none;
}

.back-link:hover { color: var(--text); }

.form-row { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-md); }

.profile-actions { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-sm); }

.provider-name { overflow-wrap: anywhere; }

.provider-meta { overflow-wrap: anywhere; }

.provider-access-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-md);
  padding: var(--space-sm) var(--space-md);
  background: var(--surface);
  border-radius: var(--radius-card);
  margin-bottom: var(--space-sm);
}

.provider-access-info { min-width: 0; }

@media (max-width: 600px) {
  .form-row { grid-template-columns: 1fr; }
}
</style>