<script setup lang="ts">
import { computed, ref } from 'vue';

import { createAccount } from './api';
import { describeError } from './errors';
import AccountForm from './AccountForm.vue';

const props = defineProps<{ address: string; notice?: string }>();

const emit = defineEmits<{ (e: 'back'): void }>();

const lead = computed(
  () =>
    `The first account on ${props.address}. ` +
    'This app remembers it so you are signed in on every launch.',
);

const busy = ref(false);
const failure = ref<{ text: string; detail: string } | null>(null);

async function submit(username: string, password: string): Promise<void> {
  busy.value = true;
  failure.value = null;
  try {
    await createAccount(props.address, username, password);
  } catch (error) {
    failure.value = describeError(error);
    busy.value = false;
  }
}
</script>

<template>
  <AccountForm
    heading="Create your account"
    :lead="lead"
    :notice="notice"
    submit-label="Create account"
    :busy="busy"
    :failure="failure"
    @submit="submit"
    @back="emit('back')"
  />
</template>
