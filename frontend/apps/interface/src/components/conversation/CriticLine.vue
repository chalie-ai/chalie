<script setup lang="ts">
import { computed } from 'vue';
import { detailOpen, toggleDetail } from '../../utils/toolCallDetails';
import { type StepCall, type StepHead } from '../../utils/turnSteps';
import StepFold from './StepFold.vue';

const props = defineProps<{ call: StepCall }>();

const expanded = computed(() => detailOpen(props.call.id));

const head: StepHead = { name: '', icon: 'glasses', word: 'Critic review' };
</script>

<template>
  <StepFold
    :head="head"
    :expandable="Boolean(call.critic_reply)"
    :expanded="expanded"
    :failed="false"
    loaded
    fail-note=""
    @toggle="toggleDetail(call.id)"
  >
    <template #body>
      <pre class="step__trace">{{ call.critic_reply }}</pre>
    </template>
  </StepFold>
</template>
