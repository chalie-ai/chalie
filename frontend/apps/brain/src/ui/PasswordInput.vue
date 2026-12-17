<script setup lang="ts">
import { computed, ref } from 'vue';
import { Icon } from '@chalie/shared';

const props = defineProps<{
  modelValue: string;
  id?: string;
  autocomplete?: string;
}>();

const emit = defineEmits<{
  (e: 'update:modelValue', value: string): void;
}>();

const visible = ref(false);
const inputType = computed(() => (visible.value ? 'text' : 'password'));

function toggle(): void {
  visible.value = !visible.value;
}
</script>

<template>
  <div class="password-input">
    <input
      :id="props.id"
      :value="props.modelValue"
      :type="inputType"
      :autocomplete="props.autocomplete"
      @input="emit('update:modelValue', ($event.target as HTMLInputElement).value)"
    />
    <button
      type="button"
      class="password-input-toggle"
      :aria-label="visible ? 'Hide password' : 'Show password'"
      @click="toggle"
    >
      <Icon :name="visible ? 'eye-off' : 'eye'" :size="16" />
    </button>
  </div>
</template>

<style scoped>
.password-input { position: relative; }

.password-input input { padding-right: 36px; }

.password-input-toggle {
  position: absolute;
  top: 50%;
  right: 4px;
  transform: translateY(-50%);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  padding: 0;
  background: transparent;
  color: var(--muted);
  border-radius: var(--radius);
  cursor: pointer;
}

.password-input-toggle:hover { color: var(--text); }
</style>