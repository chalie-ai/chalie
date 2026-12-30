<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue';
import { renderMarkup } from '../../composables/useMarkup';
import { detailOpen, lastDetail, readDetail, toggleDetail } from '../../utils/toolCallDetails';
import { CRITIC_HEAD, type StepCall } from '../../utils/turnSteps';
import StepFold from './StepFold.vue';

const props = defineProps<{ call: StepCall }>();

const expanded = computed(() => detailOpen(props.call.id));
const detail = shallowRef(lastDetail(props.call.id) ?? null);
const failed = ref(false);

const expandable = computed(() => failed.value || Boolean(detail.value?.critic_reply));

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
    :head="CRITIC_HEAD"
    :expandable="expandable"
    :expanded="expanded"
    :failed="failed"
    :loaded="Boolean(detail)"
    fail-note="Couldn't load this call."
    @toggle="toggleDetail(call.id)"
  >
    <template #body>
      <div class="step__review chalie-markup" v-html="renderMarkup(detail?.critic_reply ?? '')" />
    </template>
  </StepFold>
</template>
