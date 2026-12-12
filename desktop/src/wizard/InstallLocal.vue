<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue';

import { createAccount, installLocal, onInstallOutput, onInstallPhase } from './api';
import type { InstallPhase, UnlistenFn } from './api';
import { describeError, isKind } from './errors';
import AccountForm from './AccountForm.vue';
import Message from './Message.vue';

const props = defineProps<{ address: string }>();

const emit = defineEmits<{
  (e: 'back'): void;
  (e: 'sign-in', address: string): void;
}>();

const KEPT_LINES = 400;

const LEAD =
  'Chalie needs an account. This login is the one you will use for the Chalie being ' +
  'installed here, and this app remembers it so you are signed in on every launch.';

const ACCOUNT_LEAD =
  'Chalie is installed and running on this Mac. Only the account details were refused, so ' +
  'correcting them here creates the account — nothing is installed again.';

const PHASES: Record<InstallPhase, string> = {
  installing: 'Installing Chalie…',
  starting: 'Starting Chalie…',
  waiting: 'Waiting for Chalie to answer…',
  creating_account: 'Creating your account…',
  connecting: 'Opening Chalie…',
};

interface Line {
  id: number;
  text: string;
}

type Face = 'details' | 'install' | 'account';

const face = ref<Face>('details');
const login = ref<{ username: string; password: string } | null>(null);
const running = ref(false);
const busy = ref(false);
const phase = ref<InstallPhase>('installing');
const lines = ref<Line[]>([]);
const problem = ref<unknown>(null);
const panel = ref<HTMLElement | null>(null);

const failure = computed(() => (problem.value == null ? null : describeError(problem.value)));
const hasAccountAlready = computed(() => isKind(problem.value, 'account_exists'));

let nextLine = 0;
const listeners: Promise<UnlistenFn>[] = [];

onMounted(() => {
  listeners.push(
    onInstallPhase((next) => {
      phase.value = next;
    }),
    onInstallOutput((line) => {
      lines.value.push({ id: (nextLine += 1), text: line });
      if (lines.value.length > KEPT_LINES) {
        lines.value.splice(0, lines.value.length - KEPT_LINES);
      }
    }),
  );
});

onUnmounted(() => {
  for (const listener of listeners) void listener.then((stop) => stop());
});

watch(
  () => lines.value.length,
  () => {
    void nextTick(() => {
      if (panel.value) panel.value.scrollTop = panel.value.scrollHeight;
    });
  },
);

function landsOn(error: unknown): Face {
  return isKind(error, 'invalid_account') ? 'account' : 'install';
}

function begin(username: string, password: string): void {
  login.value = { username, password };
  face.value = 'install';
  void run();
}

async function run(): Promise<void> {
  const details = login.value;
  if (!details) return;
  running.value = true;
  problem.value = null;
  lines.value = [];
  phase.value = 'installing';
  try {
    await installLocal(details.username, details.password);
  } catch (error) {
    problem.value = error;
    running.value = false;
    face.value = landsOn(error);
  }
}

async function makeAccount(username: string, password: string): Promise<void> {
  login.value = { username, password };
  busy.value = true;
  problem.value = null;
  try {
    await createAccount(props.address, username, password);
  } catch (error) {
    problem.value = error;
    busy.value = false;
    face.value = landsOn(error);
  }
}
</script>

<template>
  <AccountForm
    v-if="face === 'details'"
    heading="Install Chalie on this Mac"
    :lead="LEAD"
    submit-label="Install"
    :busy="false"
    @submit="begin"
    @back="emit('back')"
  />

  <AccountForm
    v-else-if="face === 'account'"
    heading="Create your account"
    :lead="ACCOUNT_LEAD"
    :username="login?.username"
    submit-label="Create account"
    :busy="busy"
    :failure="failure"
    @submit="makeAccount"
    @back="emit('back')"
  />

  <template v-else>
    <h1>Installing Chalie</h1>
    <p>{{ running ? PHASES[phase] : 'The install stopped.' }}</p>

    <div ref="panel" class="output" aria-label="What the install is printing">
      <p v-for="line in lines" :key="line.id">{{ line.text }}</p>
    </div>

    <Message v-if="failure" tone="error" :text="failure.text" :detail="failure.detail" />

    <div v-if="!running" class="actions">
      <button
        v-if="hasAccountAlready"
        type="button"
        class="btn btn-primary"
        @click="emit('sign-in', address)"
      >
        Sign in instead
      </button>
      <button v-else type="button" class="btn btn-primary" @click="run">Try again</button>
      <button type="button" class="btn" @click="emit('back')">Back</button>
    </div>
  </template>
</template>
