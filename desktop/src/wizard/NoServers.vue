<script setup lang="ts">
defineProps<{ canInstall: boolean }>();

const emit = defineEmits<{
  (e: 'install'): void;
  (e: 'manual'): void;
  (e: 'search'): void;
}>();
</script>

<template>
  <h1>No Chalie found on your network</h1>
  <p>
    Check that the computer running Chalie is switched on and connected to the same network as
    this one.
  </p>

  <div class="choices">
    <button v-if="canInstall" type="button" class="btn btn-primary" @click="emit('install')">
      Install Chalie on this computer
      <small>Set it up here. It runs in the background and starts when your computer does.</small>
    </button>
    <button
      type="button"
      :class="canInstall ? 'btn' : 'btn btn-primary'"
      @click="emit('manual')"
    >
      Connect to my Chalie
      <small>Chalie already runs on another computer or server you own.</small>
    </button>
  </div>

  <button type="button" class="btn btn-link" @click="emit('search')">Search again</button>
</template>
