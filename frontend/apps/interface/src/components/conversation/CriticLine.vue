<script setup lang="ts">
import { Icon } from '@chalie/shared';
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
    @toggle="toggleDetail(call.id)"
  >
    <template #head>
      <Icon
        v-if="call.state === 'error'"
        name="x"
        class="step__failed"
        :size="16"
        role="img"
        aria-hidden="false"
        aria-label="failed"
      />
    </template>
    <template #body>
      <div class="trace-body__inner">
        <pre class="step__trace">{{ call.critic_reply }}</pre>
      </div>
    </template>
  </StepFold>
</template>
