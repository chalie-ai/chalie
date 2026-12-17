<script setup lang="ts">
import { onMounted, ref } from 'vue';
import { getAccessToken, isAppMode } from '@chalie/shared';
import { auth, AuthError, HttpError } from '../api/auth';
import { getNextDest } from './nextDest';
import { appAuthParams, handoffToApp } from './appHandoff';

const username = ref('');
const password = ref('');
const pending = ref(false);
const errorMsg = ref('');

const appMode = isAppMode();
const appChecked = ref(!appMode);
const appHasToken = ref(true);

const usernameInput = ref<HTMLInputElement | null>(null);

onMounted(() => {
  if (appMode) {
    void getAccessToken().then(
      (token) => {
        appHasToken.value = token !== null;
        appChecked.value = true;
      },
      () => {
        appHasToken.value = true;
        appChecked.value = true;
      },
    );
    return;
  }
  usernameInput.value?.focus();
});

function signIn(): void {
  window.location.reload();
}

async function handleSubmit() {
  errorMsg.value = '';

  if (!username.value.trim() || !password.value) {
    errorMsg.value = 'Username and password required.';
    return;
  }

  pending.value = true;
  try {
    await auth.login(username.value.trim(), password.value);
    const params = appAuthParams();
    if (params) {
      await handoffToApp(params);
      return;
    }
    window.location.replace(getNextDest());
  } catch (err) {
    if (err instanceof AuthError) {
      errorMsg.value = 'Invalid credentials.';
    } else if (err instanceof HttpError) {
      errorMsg.value =
        err.status === 403 && err.error === 'account_deactivated'
          ? 'This account is turned off. Ask the person who runs this Chalie to turn it back on.'
          : 'Login failed.';
    } else {
      errorMsg.value = 'Network error.';
    }
    pending.value = false;
  }
}
</script>

<template>
  <div class="login-card">
    <h1>Welcome back</h1>
    <p>Sign in to continue to Chalie.</p>

    <form v-if="appChecked && (!appMode || appHasToken)" @submit.prevent="handleSubmit">
      <label for="username">Username</label>
      <input
        id="username"
        ref="usernameInput"
        v-model="username"
        type="text"
        name="username"
        autocomplete="username"
        required
        :disabled="pending"
      />

      <label for="password">Password</label>
      <input
        id="password"
        v-model="password"
        type="password"
        name="password"
        autocomplete="current-password"
        required
        :disabled="pending"
      />

      <button type="submit" class="btn btn-primary" :disabled="pending">
        {{ pending ? 'Signing in...' : 'Sign in' }}
      </button>

      <div class="login-error">{{ errorMsg }}</div>
    </form>

    <button v-else-if="appChecked" type="button" class="btn btn-primary" @click="signIn">
      Sign in
    </button>
  </div>
</template>
