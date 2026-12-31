<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue';
import { detailOpen, lastDetail, readDetail, toggleDetail } from '../../utils/toolCallDetails';
import { type StepCall, type StepHead } from '../../utils/turnSteps';
import StepFold from './StepFold.vue';

const props = defineProps<{ call: StepCall }>();

const expanded = computed(() => detailOpen(props.call.id));
const detail = shallowRef(lastDetail(props.call.id) ?? null);
const failed = ref(false);

const expandable = computed(() => failed.value || Boolean(detail.value?.critic_reply));

const head: StepHead = { name: '', icon: 'glasses', word: 'Critic review' };

async function load(): Promise<void> {
  try {
    detail.value = await readDetail({ id: props.call.id, state: props.call.state });
    failed.value = false;
  } catch (err) {
    console.error(`Couldn't load critic call ${props.call.id}`, err);
    failed.value = true;
  }
}

watch(expanded, load, { immediate: true });
</script>

<template>
  <StepFold
    :head="head"
    :expandable="expandable"
    :expanded="expanded"
    :failed="failed"
    :loaded="Boolean(detail)"
    fail-note="Couldn't load this call."
    @toggle="toggleDetail(call.id)"
  >
    <template #body>
      <pre class="step__trace">{{ detail?.critic_reply }}</pre>
    </template>
  </StepFold>
</template>
