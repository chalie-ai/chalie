<script setup lang="ts">
import type { DiscoveredServer } from './api';

defineProps<{ servers: DiscoveredServer[] }>();

const emit = defineEmits<{
  (e: 'connect', server: DiscoveredServer): void;
  (e: 'manual'): void;
  (e: 'search'): void;
}>();

function host(address: string): string {
  return address.replace(/^https?:\/\//, '');
}
</script>

<template>
  <h1>We found Chalie on your network</h1>

  <div class="servers">
    <div v-for="server in servers" :key="server.address" class="server">
      <div class="server__text">
        <b class="server__name">Chalie on {{ server.name }}</b>
        <span class="server__host">{{ host(server.address) }}</span>
      </div>
      <button type="button" class="btn btn-primary" @click="emit('connect', server)">
        Connect
      </button>
    </div>
  </div>

  <button type="button" class="btn btn-link" @click="emit('search')">Search again</button>
  <button type="button" class="btn btn-link" @click="emit('manual')">
    Connect to a different Chalie
  </button>
</template>
