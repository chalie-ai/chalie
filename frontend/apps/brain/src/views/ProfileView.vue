<script setup lang="ts">
import { LoadingSkeleton } from '@chalie/shared';
import { computed, onMounted, ref } from 'vue';
import type { ProfileDetails } from '../api/profile';
import { profile } from '../api/profile';
import { apiErrorMessage } from '../api/http';
import { useAccountStore } from '../stores/account';
import AvatarPicker from '../ui/AvatarPicker.vue';

const accountStore = useAccountStore();

const details = ref<ProfileDetails | null>(null);
const loading = ref(true);
const loadError = ref<string | null>(null);

const avatar = ref('a0');
const avatarError = ref<string | null>(null);

const name = ref('');
const gender = ref<string | null>(null);
const dob = ref('');
const introduction = ref<string | null>(null);
const saving = ref(false);
const savedNote = ref(false);
const aboutError = ref<string | null>(null);

const usernameInput = ref('');
const renaming = ref(false);
const usernameNote = ref(false);
const usernameError = ref<string | null>(null);

const currentPassword = ref('');
const newPassword = ref('');
const changingPassword = ref(false);
const passwordNote = ref(false);
const passwordError = ref<string | null>(null);

const introductionText = computed(() =>
  introduction.value !== null
    ? `Chalie is told: "${introduction.value}" Empty fields are left out.`
    : 'Chalie is told nothing about you yet.',
);

function syncStore(d: ProfileDetails): void {
  accountStore.setAccount({
    id: d.id,
    username: d.username,
    name: d.name,
    avatar: d.avatar,
    is_master: d.is_master,
  });
}

function applyDetails(d: ProfileDetails): void {
  details.value = d;
  avatar.value = d.avatar;
  name.value = d.name ?? '';
  gender.value = d.gender;
  dob.value = d.dob ?? '';
  introduction.value = d.introduction;
  usernameInput.value = d.username;
  syncStore(d);
}

async function load(): Promise<void> {
  loading.value = true;
  loadError.value = null;
  try {
    applyDetails(await profile.details());
  } catch (e) {
    loadError.value = apiErrorMessage(e, 'Failed to load the profile');
  } finally {
    loading.value = false;
  }
}

onMounted(load);

async function onPickAvatar(preset: string): Promise<void> {
  const current = details.value;
  if (current === null) return;
  avatar.value = preset;
  avatarError.value = null;
  try {
    applyDetails(
      await profile.update({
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
    const { avatar: token } = await profile.uploadAvatar(blob);
    avatar.value = token;
    const current = details.value;
    if (current !== null) {
      const updated = { ...current, avatar: token };
      details.value = updated;
      syncStore(updated);
    }
  } catch (e) {
    avatarError.value = apiErrorMessage(e, 'Could not upload the avatar');
  }
}

async function saveAbout(): Promise<void> {
  if (saving.value) return;
  saving.value = true;
  savedNote.value = false;
  aboutError.value = null;
  try {
    const trimmed = name.value.trim();
    applyDetails(
      await profile.update({
        name: trimmed === '' ? null : trimmed,
        gender: gender.value,
        dob: dob.value === '' ? null : dob.value,
        avatar: avatar.value,
      }),
    );
    savedNote.value = true;
  } catch (e) {
    aboutError.value = apiErrorMessage(e, 'Could not save your details');
  } finally {
    saving.value = false;
  }
}

async function changeUsername(): Promise<void> {
  if (renaming.value) return;
  renaming.value = true;
  usernameNote.value = false;
  usernameError.value = null;
  try {
    applyDetails(await profile.rename(usernameInput.value.trim()));
    usernameNote.value = true;
  } catch (e) {
    usernameError.value = apiErrorMessage(e, 'Could not change the username');
  } finally {
    renaming.value = false;
  }
}

async function changePassword(): Promise<void> {
  if (changingPassword.value) return;
  changingPassword.value = true;
  passwordNote.value = false;
  passwordError.value = null;
  try {
    await profile.changePassword(currentPassword.value, newPassword.value);
    currentPassword.value = '';
    newPassword.value = '';
    passwordNote.value = true;
  } catch (e) {
    passwordError.value = apiErrorMessage(e, 'Could not change the password');
  } finally {
    changingPassword.value = false;
  }
}
</script>

<template>
  <div class="profile-page">
    <div class="panel-header">
      <h2>Profile</h2>
    </div>

    <p v-if="loadError" class="profile-error" role="alert">{{ loadError }}</p>

    <LoadingSkeleton v-else-if="loading" class="loading" :rows="4" />

    <template v-else-if="details !== null">
      <h3 class="section-head">Avatar</h3>
      <AvatarPicker
        :model-value="avatar"
        :user-id="details.id"
        @update:model-value="onPickAvatar"
        @upload="onUploadAvatar"
      />
      <p v-if="avatarError" class="profile-error" role="alert">{{ avatarError }}</p>

      <h3 class="section-head">About you</h3>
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
          <input id="profileDob" v-model="dob" type="date" />
        </div>
      </div>
      <p class="profile-intro">{{ introductionText }}</p>
      <div class="profile-actions">
        <button type="button" class="btn btn-primary" :disabled="saving" @click="saveAbout">
          Save
        </button>
        <span v-if="savedNote" class="profile-note" role="status">Saved</span>
      </div>
      <p v-if="aboutError" class="profile-error" role="alert">{{ aboutError }}</p>

      <h3 class="section-head">Sign-in</h3>
      <div class="form-group">
        <label for="profileUsername">Username</label>
        <div class="username-row">
          <input
            id="profileUsername"
            v-model="usernameInput"
            type="text"
            autocomplete="off"
            class="username-input"
          />
          <button type="button" class="btn" :disabled="renaming" @click="changeUsername">
            Change username
          </button>
        </div>
      </div>
      <p v-if="usernameNote" class="profile-note" role="status">Username changed</p>
      <p v-if="usernameError" class="profile-error" role="alert">{{ usernameError }}</p>
      <div class="form-row">
        <div class="form-group">
          <label for="profileCurrentPassword">Current password</label>
          <input
            id="profileCurrentPassword"
            v-model="currentPassword"
            type="password"
            autocomplete="current-password"
          />
        </div>
        <div class="form-group">
          <label for="profileNewPassword">New password</label>
          <input
            id="profileNewPassword"
            v-model="newPassword"
            type="password"
            autocomplete="new-password"
          />
        </div>
      </div>
      <div>
        <button type="button" class="btn" :disabled="changingPassword" @click="changePassword">
          Change password
        </button>
      </div>
      <p v-if="passwordNote" class="profile-note" role="status">Password changed</p>
      <p v-if="passwordError" class="profile-error" role="alert">{{ passwordError }}</p>
    </template>
  </div>
</template>

<style scoped>
.profile-page { max-width: 560px; }

.form-row { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-md); }

.username-row { display: flex; gap: var(--space-sm); }
.username-input { flex: 1; min-width: 0; }

.profile-intro { margin: 0 0 var(--space-md); color: var(--muted); font-size: var(--fs-body); line-height: 1.5; }

.profile-actions { display: flex; align-items: center; gap: var(--space-sm); }

.profile-note { color: var(--allow-text); font-size: var(--fs-body); }

.profile-error { margin: var(--space-sm) 0 0; color: var(--deny-text); font-size: var(--fs-body); }

@media (max-width: 600px) {
  .form-row { grid-template-columns: 1fr; }
}
</style>