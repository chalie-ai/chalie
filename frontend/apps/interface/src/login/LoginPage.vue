<script setup lang="ts">
import { onMounted, ref } from 'vue';
import { auth, AuthError, HttpError } from '../api/auth';

function getNextDest(): string {
  const next = new URLSearchParams(window.location.search).get('next');
  return next && next.startsWith('/') ? next : '/';
}

const username = ref('');
const password = ref('');
const pending = ref(false);
const errorMsg = ref('');

const usernameInput = ref<HTMLInputElement | null>(null);

onMounted(() => {
  usernameInput.value?.focus();
});

async function handleSubmit() {
  errorMsg.value = '';

  if (!username.value.trim() || !password.value) {
    errorMsg.value = 'Username and password required.';
    return;
  }

  pending.value = true;
  try {
    await auth.login(username.value.trim(), password.value);
    window.location.replace(getNextDest());
  } catch (err) {
    if (err instanceof AuthError) {
      errorMsg.value = 'Invalid credentials.';
    } else if (err instanceof HttpError) {
      errorMsg.value = 'Login failed.';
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

    <form @submit.prevent="handleSubmit">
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
  </div>
</template>
