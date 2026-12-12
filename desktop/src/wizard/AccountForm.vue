<script setup lang="ts">
import { computed, ref } from 'vue';

import Message from './Message.vue';

const MIN_PASSWORD_LENGTH = 8;

const props = defineProps<{
  heading: string;
  lead: string;
  notice?: string;
  submitLabel: string;
  busy: boolean;
  failure?: { text: string; detail: string } | null;
  username?: string;
}>();

const emit = defineEmits<{
  (e: 'submit', username: string, password: string): void;
  (e: 'back'): void;
}>();

const username = ref(props.username ?? '');
const password = ref('');
const confirmation = ref('');
const asked = ref(false);

const problem = computed(() => {
  if (username.value.trim() === '') return 'Choose a username.';
  if (password.value.length < MIN_PASSWORD_LENGTH) {
    return `The password needs at least ${MIN_PASSWORD_LENGTH} characters.`;
  }
  if (confirmation.value !== password.value) return 'The two passwords do not match.';
  return '';
});

function submit(): void {
  asked.value = true;
  if (problem.value !== '') return;
  emit('submit', username.value.trim(), password.value);
}
</script>

<template>
  <h1>{{ heading }}</h1>
  <p>{{ lead }}</p>

  <form @submit.prevent="submit">
    <fieldset :disabled="busy">
      <Message v-if="notice" :text="notice" />

      <label for="username">Username</label>
      <input id="username" v-model="username" autocapitalize="off" autocorrect="off"
             spellcheck="false" autocomplete="username" enterkeyhint="go" />

      <label for="password">Password</label>
      <input id="password" v-model="password" type="password" autocomplete="new-password" />

      <label for="confirmation">Password again</label>
      <input id="confirmation" v-model="confirmation" type="password"
             autocomplete="new-password" />

      <Message v-if="asked && problem" tone="error" :text="problem" />
      <Message v-else-if="failure" tone="error" :text="failure.text" :detail="failure.detail" />

      <div class="actions">
        <button type="submit" class="btn btn-primary">
          {{ busy ? 'Working…' : submitLabel }}
        </button>
        <button type="button" class="btn" @click="emit('back')">Back</button>
      </div>
    </fieldset>
  </form>
</template>
