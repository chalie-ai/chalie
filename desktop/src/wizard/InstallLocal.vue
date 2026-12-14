<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue';

import { installLocal, onInstallOutput, onInstallPhase } from './api';
import type { InstallPhase, UnlistenFn } from './api';
import { describeError } from './errors';
import Message from './Message.vue';

const emit = defineEmits<{ (e: 'back'): void }>();

const KEPT_LINES = 400;

const LEAD = 'This installs and starts Chalie on this Mac, then opens a sign-in window for it.';

const PHASES: Record<InstallPhase, string> = {
  installing: 'Installing Chalie…',
  starting: 'Starting Chalie…',
  waiting: 'Waiting for Chalie to answer…',
  connecting: 'Opening Chalie…',
};

interface Line {
  id: number;
  text: string;
}

type Face = 'intro' | 'install';

const face = ref<Face>('intro');
const running = ref(false);
const phase = ref<InstallPhase>('installing');
const lines = ref<Line[]>([]);
const problem = ref<unknown>(null);
const panel = ref<HTMLElement | null>(null);

const failure = computed(() => (problem.value == null ? null : describeError(problem.value)));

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

function begin(): void {
  face.value = 'install';
  void run();
}

async function run(): Promise<void> {
  running.value = true;
  problem.value = null;
  lines.value = [];
  phase.value = 'installing';
  try {
    await installLocal();
  } catch (error) {
    problem.value = error;
    running.value = false;
  }
}
</script>

<template>
  <template v-if="face === 'intro'">
    <h1>Install Chalie on this Mac</h1>
    <p>{{ LEAD }}</p>
    <div class="actions">
      <button type="button" class="btn btn-primary" @click="begin">Install</button>
      <button type="button" class="btn" @click="emit('back')">Back</button>
    </div>
  </template>

  <template v-else>
    <h1>Installing Chalie</h1>
    <p>{{ running ? PHASES[phase] : 'The install stopped.' }}</p>

    <div ref="panel" class="output" aria-label="What the install is printing">
      <p v-for="line in lines" :key="line.id">{{ line.text }}</p>
    </div>

    <Message v-if="failure" tone="error" :text="failure.text" :detail="failure.detail" />

    <div v-if="!running" class="actions">
      <button type="button" class="btn btn-primary" @click="run">Try again</button>
      <button type="button" class="btn" @click="emit('back')">Back</button>
    </div>
  </template>
</template>