<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { useSessionStore } from '../../stores/session';

const session = useSessionStore();
</script>

<template>
  <div v-if="session.errorMessage" class="dock-error" role="alert">
    <Icon name="triangle-alert" class="dock-error__icon" :size="16" />
    <span class="dock-error__text">{{ session.errorMessage }}</span>
    <button
      class="dock-error__close"
      type="button"
      aria-label="Dismiss error"
      @click="session.errorMessage = null"
    >
      <Icon name="x" :size="16" />
    </button>
  </div>
</template>
