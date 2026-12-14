<script setup lang="ts">
import { RouterView } from 'vue-router';
import SubNavPills from '../ui/SubNavPills.vue';
</script>

<template>
  <div class="panel-header"><h2>Cognition</h2></div>
  <SubNavPills section="cognition" />
  <RouterView />
</template>

<style scoped>
@media (max-width: 900px) {
  .panel-header {
    display: none;
  }
}
</style>
