<script setup lang="ts">
import { ref, watch } from 'vue';

import { resolveServer } from './api';
import { describeError } from './errors';
import Message from './Message.vue';

const emit = defineEmits<{
  (e: 'ready', address: string, hasAccount: boolean): void;
  (e: 'back'): void;
}>();

const input = ref('');
const busy = ref(false);
const failure = ref<{ text: string; detail: string } | null>(null);

watch(input, () => {
  failure.value = null;
});

async function connect(): Promise<void> {
  busy.value = true;
  failure.value = null;
  try {
    const server = await resolveServer(input.value.trim());
    emit('ready', server.address, server.status.has_master_account);
  } catch (error) {
    failure.value = describeError(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <h1>What is your Chalie address?</h1>
  <p>You only need a port if you changed it, for example 192.168.1.20:8081.</p>

  <form @submit.prevent="connect">
    <fieldset :disabled="busy">
      <label for="address">Address</label>
      <input id="address" v-model="input" required autocapitalize="off" autocorrect="off"
             spellcheck="false" inputmode="url" enterkeyhint="go"
             placeholder="192.168.1.20 or chalie.example.com" />

      <Message v-if="failure" tone="error" :text="failure.text" :detail="failure.detail" />

      <div class="actions">
        <button type="submit" class="btn btn-primary">
          {{ busy ? 'Connecting…' : 'Connect' }}
        </button>
        <button type="button" class="btn" @click="emit('back')">Back</button>
      </div>
    </fieldset>
  </form>
</template>
