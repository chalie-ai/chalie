<script setup lang="ts">
import { Icon, LoadingSkeleton } from '@chalie/shared';
import { onMounted, ref } from 'vue';
import type { ProfileDetails } from '../api/profile';
import { profile } from '../api/profile';
import { apiErrorMessage } from '../api/http';
import { useAccountStore } from '@chalie/shared';
import AvatarPicker from '../ui/AvatarPicker.vue';
import ChangePasswordModal from '../ui/ChangePasswordModal.vue';

const accountStore = useAccountStore();

const details = ref<ProfileDetails | null>(null);
const loading = ref(true);
const loadError = ref<string | null>(null);

const avatar = ref('a0');
const avatarError = ref<string | null>(null);

const name = ref('');
const gender = ref<string | null>(null);
const dob = ref('');
const saving = ref(false);
const aboutError = ref<string | null>(null);

const username = ref('');

const showPasswordModal = ref(false);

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
  username.value = d.username;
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
      const updated = { ...current, avatar: token, uploaded_avatar: token };
      details.value = updated;
      syncStore(updated);
    }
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
    applyDetails(
      await profile.update({
        username: trimmedUsername,
        name: trimmed === '' ? null : trimmed,
        gender: gender.value,
        dob: dob.value === '' ? null : dob.value,
        avatar: avatar.value,
      }),
    );
  } catch (e) {
    aboutError.value = apiErrorMessage(e, 'Could not save your details');
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <div class="profile-page">
    <div class="panel-header">
      <h2>Profile</h2>
    </div>

    <p v-if="loadError" class="form-alert" role="alert">{{ loadError }}</p>

    <LoadingSkeleton v-else-if="loading" class="loading" :rows="4" />

    <template v-else-if="details !== null">
      <h3 class="section-head">Avatar</h3>
      <AvatarPicker
        :model-value="avatar"
        :uploaded="details.uploaded_avatar"
        :user-id="details.id"
        @update:model-value="onPickAvatar"
        @upload="onUploadAvatar"
      />
      <p v-if="avatarError" class="form-alert" role="alert">{{ avatarError }}</p>

      <h3 class="section-head">About you</h3>
      <div class="form-group">
        <label for="profileUsername">Username</label>
        <input
          id="profileUsername"
          v-model="username"
          type="text"
          autocomplete="off"
          required
        />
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
          <input id="profileDob" v-model="dob" type="date" />
        </div>
      </div>
      <div class="profile-actions">
        <button type="button" class="btn btn-primary" :disabled="saving" @click="saveAbout">
          <Icon v-if="saving" name="loader-circle" :size="16" class="spinning" />
          Save
        </button>
        <button type="button" class="btn" @click="showPasswordModal = true">Change password</button>
      </div>
      <p v-if="aboutError" class="form-alert" role="alert">{{ aboutError }}</p>
    </template>

    <ChangePasswordModal v-model="showPasswordModal" />
  </div>
</template>

<style scoped>
.profile-page { max-width: 560px; }

.form-row { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-md); }

.profile-actions { display: flex; align-items: center; justify-content: space-between; gap: var(--space-sm); }

@media (max-width: 600px) {
  .form-row { grid-template-columns: 1fr; }
}
</style>