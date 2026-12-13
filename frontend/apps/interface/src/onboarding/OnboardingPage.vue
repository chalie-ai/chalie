<script setup lang="ts">
import { reactive, ref } from 'vue';
import { auth, HttpError } from '../api/auth';
import { getNextDest } from '../login/nextDest';
import { appAuthParams, handoffToApp } from '../login/appHandoff';

const username = ref('');
const password = ref('');
const confirmPassword = ref('');
const pending = ref(false);

const fieldErrors = reactive<{ username: string; password: string; confirm: string }>({
  username: '',
  password: '',
  confirm: '',
});
const formError = ref('');

const usernameInput = ref<HTMLInputElement | null>(null);
const passwordInput = ref<HTMLInputElement | null>(null);
const confirmInput = ref<HTMLInputElement | null>(null);

function clearError(field: 'username' | 'password' | 'confirm'): void {
  fieldErrors[field] = '';
  formError.value = '';
}

async function handleAccountSubmit(): Promise<void> {
  formError.value = '';
  fieldErrors.username = '';
  fieldErrors.password = '';
  fieldErrors.confirm = '';

  let firstInvalid: HTMLInputElement | null = null;

  if (!username.value.trim()) {
    console.warn('[Onboarding] Username required');
    fieldErrors.username = 'Enter a username.';
    firstInvalid ??= usernameInput.value;
  }
  if (password.value.length < 8) {
    console.warn('[Onboarding] Password must be at least 8 characters');
    fieldErrors.password = 'Use at least 8 characters.';
    firstInvalid ??= passwordInput.value;
  }
  if (password.value !== confirmPassword.value) {
    console.warn('[Onboarding] Passwords do not match');
    fieldErrors.confirm = 'Passwords do not match.';
    firstInvalid ??= confirmInput.value;
  }

  if (fieldErrors.username || fieldErrors.password || fieldErrors.confirm) {
    firstInvalid?.focus();
    return;
  }

  pending.value = true;
  try {
    await auth.register(username.value.trim(), password.value);
    const params = appAuthParams();
    if (params) {
      await handoffToApp(params);
      return;
    }
    const next = getNextDest();
    window.location.replace(next === '/' ? '/brain/' : next);
  } catch (err) {
    if (err instanceof HttpError && err.status === 409) {
      console.warn('[Onboarding] Account already exists', err);
      formError.value = 'An account already exists. Sign in instead.';
    } else if (err instanceof HttpError) {
      console.warn(
        `[Onboarding] ${err.error ?? `Failed to create account (HTTP ${err.status})`}`,
        err,
      );
      formError.value = err.error ?? `Couldn't create the account (HTTP ${err.status}).`;
    } else {
      console.warn('[Onboarding] Network error', err);
      formError.value = "Couldn't reach Chalie. Check your connection and try again.";
    }
  } finally {
    pending.value = false;
  }
}
</script>

<template>
  <div class="ob-container">
    <div class="ob-card">
      <div class="ob-card-header">
        <h1>Create Master Account</h1>
        <p>Your gateway to the Chalie dashboard.</p>
      </div>

      <div class="warning-box">
        <h3>⚠ Critical — Read Before Continuing</h3>
        <p>
          This is your Master Account. It is the only credential that controls access to the Chalie
          dashboard and system configuration.
        </p>
        <p>
          There is no password recovery. If you forget your username or password, you will be
          permanently locked out. All cognitive memory and configuration will be inaccessible.
        </p>
        <p>Write your credentials down and store them somewhere safe before continuing.</p>
      </div>

      <form novalidate @submit.prevent="handleAccountSubmit">
        <div class="form-group">
          <label for="accountUsername">Username</label>
          <input
            id="accountUsername"
            ref="usernameInput"
            v-model="username"
            type="text"
            autocomplete="username"
            required
            :disabled="pending"
            :aria-invalid="fieldErrors.username ? 'true' : undefined"
            :aria-describedby="fieldErrors.username ? 'accountUsernameError' : undefined"
            @input="clearError('username')"
          />
          <p v-if="fieldErrors.username" id="accountUsernameError" class="field-error">
            {{ fieldErrors.username }}
          </p>
        </div>
        <div class="form-group">
          <label for="accountPassword">Password</label>
          <input
            id="accountPassword"
            ref="passwordInput"
            v-model="password"
            type="password"
            required
            :disabled="pending"
            :aria-invalid="fieldErrors.password ? 'true' : undefined"
            :aria-describedby="fieldErrors.password ? 'accountPasswordError' : undefined"
            @input="clearError('password')"
          />
          <p v-if="fieldErrors.password" id="accountPasswordError" class="field-error">
            {{ fieldErrors.password }}
          </p>
        </div>
        <div class="form-group">
          <label for="accountConfirmPassword">Confirm Password</label>
          <input
            id="accountConfirmPassword"
            ref="confirmInput"
            v-model="confirmPassword"
            type="password"
            required
            :disabled="pending"
            :aria-invalid="fieldErrors.confirm ? 'true' : undefined"
            :aria-describedby="fieldErrors.confirm ? 'accountConfirmPasswordError' : undefined"
            @input="clearError('confirm')"
          />
          <p v-if="fieldErrors.confirm" id="accountConfirmPasswordError" class="field-error">
            {{ fieldErrors.confirm }}
          </p>
        </div>
        <div class="form-actions">
          <button type="submit" class="btn btn-primary" :disabled="pending">
            {{ pending ? 'Creating...' : 'Create Account' }}
          </button>
        </div>
        <p v-if="formError" class="form-error" role="alert">{{ formError }}</p>
      </form>
    </div>
  </div>
</template>

<style scoped lang="scss">
.ob-container {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
}

.ob-card {
  width: 100%;
  max-width: 500px;
  padding: 40px;
  background: var(--surface);
}

.ob-card-header {
  text-align: center;
  margin-bottom: 32px;

  h1 {
    font-size: var(--fs-title);
    font-weight: 500;
    margin-bottom: 0.25rem;
  }

  p {
    color: var(--muted);
    font-size: var(--fs-body);
    margin-bottom: 0;
  }
}

.warning-box {
  padding: 16px;
  margin-bottom: 24px;
  background: var(--surface-2);

  h3 {
    color: var(--deny-text);
    font-size: var(--fs-body);
    margin-bottom: 8px;
  }

  p {
    font-size: var(--fs-body);
    color: var(--text);
    line-height: 1.6;
    margin-bottom: 6px;

    &:last-child {
      margin-bottom: 0;
    }
  }
}

.form-group {
  margin-bottom: 20px;

  label {
    display: block;
    font-size: var(--fs-body);
    color: var(--muted);
    margin-bottom: 0.35rem;
  }

  input {
    display: block;
    width: 100%;

    &:disabled {
      opacity: 0.6;
      cursor: not-allowed;
    }
  }
}

.field-error {
  color: var(--deny-text);
  font-size: var(--fs-body);
  margin: var(--space-xs) 0 0;
}

.form-error {
  color: var(--deny-text);
  font-size: var(--fs-body);
  margin: var(--space-sm) 0 0;
}

.form-actions {
  display: flex;
  gap: 12px;
  margin-top: 28px;
}

.btn-primary {
  flex: 1;
}

@media (max-width: 600px) {
  .ob-card {
    padding: 24px;
  }
}
</style>
