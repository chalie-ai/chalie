<script setup lang="ts">
import { VueDatePicker } from '@vuepic/vue-datepicker';
import '@vuepic/vue-datepicker/dist/main.css';
import { useThemeStore } from '@chalie/shared';
import { computed } from 'vue';

const props = defineProps<{
  id?: string;
  modelValue: string;
}>();

const emit = defineEmits<{
  'update:model-value': [value: string];
}>();

const themeStore = useThemeStore();

const dateValue = computed(() => (props.modelValue === '' ? null : props.modelValue));
const minDate = new Date(1900, 0, 1);
const maxDate = new Date();
const formats = { input: 'yyyy-MM-dd' };

function onModelUpdate(value: string | null): void {
  emit('update:model-value', value ?? '');
}

function discardTextEdit(event: Event): void {
  if (event.target instanceof HTMLInputElement) event.target.value = props.modelValue;
}
</script>

<template>
  <VueDatePicker
    class="dob-datepicker"
    :model-value="dateValue"
    model-type="yyyy-MM-dd"
    :input-attrs="{ id: props.id }"
    :formats="formats"
    :min-date="minDate"
    :max-date="maxDate"
    :time-config="{ enableTimePicker: false }"
    :flow="{ steps: ['year', 'month', 'calendar'] }"
    auto-apply
    teleport="body"
    :dark="themeStore.theme === 'dark'"
    @input.capture.stop="discardTextEdit"
    @update:model-value="onModelUpdate"
  />
</template>

<style>
.dp--theme-dark,
.dp--theme-light {
  --dp-background-color: var(--surface);
  --dp-text-color: var(--text);
  --dp-hover-color: var(--surface-2);
  --dp-hover-text-color: var(--text);
  --dp-hover-icon-color: var(--text);
  --dp-primary-color: var(--pink);
  --dp-primary-text-color: var(--on-pink);
  --dp-primary-disabled-color: var(--muted);
  --dp-secondary-color: var(--muted);
  --dp-border-color: var(--line);
  --dp-menu-border-color: var(--line);
  --dp-border-color-hover: var(--muted);
  --dp-border-color-focus: var(--line);
  --field-line-hover: var(--muted);
  --dp-disabled-color: var(--surface-2);
  --dp-disabled-color-text: var(--muted);
  --dp-icon-color: var(--muted);
  --dp-danger-color: var(--pink);
  --dp-success-color: var(--pink);
  --dp-success-color-disabled: var(--muted);
  --dp-marker-color: var(--pink);
  --dp-tooltip-color: var(--surface-2);
  --dp-scroll-bar-background: var(--surface-2);
  --dp-scroll-bar-color: var(--muted);
  --dp-loader: 5px solid var(--pink);
  --dp-border-radius: var(--radius);
  --dp-cell-border-radius: var(--radius);
  --dp-font-family: var(--font-ui);
  --dp-font-size: var(--fs-body);
}
</style>