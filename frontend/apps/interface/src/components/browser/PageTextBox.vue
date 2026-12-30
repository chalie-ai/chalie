<script setup lang="ts">
import { onMounted, ref, watch } from 'vue';
import { textChange, type KeyInput, type TextFieldState } from '../../utils/browserInput';

const props = defineProps<{
  field: TextFieldState;
  place: { left: string; top: string; width: string; height: string };
  edit: (change: { start: number; end: number | null; text: string }) => number;
}>();

const emit = defineEmits<{
  key: [e: KeyboardEvent, event: KeyInput['event']];
  blur: [];
}>();

const first = props.field;
const elRef = ref<HTMLTextAreaElement | HTMLInputElement | null>(null);

let base = '';
let sent = 0;
let composing = false;

function adopt(): void {
  const el = elRef.value;
  if (!el || composing) return;
  const field = props.field;
  if (field.value === null || field.seq < sent) return;
  if (field.value === el.value) return;
  el.value = field.value;
  base = el.value;
  el.setSelectionRange(field.start ?? el.value.length, field.end ?? field.start ?? el.value.length);
}

function push(): void {
  const el = elRef.value;
  if (!el || el.value === base) return;
  const change =
    props.field.value === null
      ? { start: 0, end: null, text: el.value }
      : textChange(base, el.value);
  if (!change) return;
  base = el.value;
  sent = props.edit(change);
}

function onCompositionStart(): void {
  composing = true;
}

function onCompositionEnd(): void {
  composing = false;
  push();
  adopt();
}

function onKey(e: KeyboardEvent, event: KeyInput['event']): void {
  if (e.key === 'F6') return;
  if (
    event === 'keyUp' ||
    e.key === 'Tab' ||
    e.key === 'Escape' ||
    (e.key === 'Enter' && (e.ctrlKey || e.metaKey))
  ) {
    emit('key', e, event);
    return;
  }
  e.stopPropagation();
  if (e.isComposing || e.keyCode === 229) return;
  const el = elRef.value;
  if (!el) return;
  if (e.key === 'Enter' && !first.multiline) {
    e.preventDefault();
    sent = props.edit({
      start: el.selectionStart ?? el.value.length,
      end: el.selectionEnd ?? el.value.length,
      text: '\n',
    });
  }
  if (e.key === 'Backspace' && props.field.value === null && el.value === '') {
    sent = props.edit({ start: 0, end: null, text: '' });
  }
}

function focus(): void {
  elRef.value?.focus();
}

onMounted(adopt);

watch(() => props.field, adopt, { flush: 'post' });

defineExpose({ focus });
</script>

<template>
  <component
    :is="first.multiline ? 'textarea' : 'input'"
    ref="elRef"
    class="page-text-box"
    :class="{ 'page-text-box--hidden': !field.shown }"
    :style="place"
    :type="first.multiline ? undefined : first.password ? 'password' : 'text'"
    aria-label="Type into the page"
    autocomplete="off"
    :inputmode="first.inputmode"
    :autocapitalize="first.autocapitalize"
    :autocorrect="first.autocorrect"
    :spellcheck="first.autocorrect !== 'off'"
    @keydown="onKey($event, 'keyDown')"
    @keyup="onKey($event, 'keyUp')"
    @input="push"
    @compositionstart="onCompositionStart"
    @compositionend="onCompositionEnd"
    @blur="emit('blur')"
  />
</template>

<style scoped lang="scss">
.page-text-box {
  position: absolute;
  box-sizing: border-box;
  margin: 0;
  padding: 0 6px;
  border: 2px solid var(--violet);
  border-radius: 6px;
  background: var(--surface);
  color: var(--text);
  font-size: 16px;
  resize: none;
  outline: none;
}

textarea.page-text-box {
  padding: 4px 6px;
}

.page-text-box--hidden {
  opacity: 0;
  pointer-events: none;
}
</style>
