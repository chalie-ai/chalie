<script setup lang="ts">
import { computed, ref } from 'vue';
import { Icon, LoadingSkeleton } from '@chalie/shared';
import type { DeviceWrapper } from '../../api/devices';
import { devices as devicesApi } from '../../api/devices';
import { useBrainAction } from '../../composables/useBrainAction';
import { useBrainResource } from '../../composables/useBrainResource';
import { formatDate } from '../../utils/format';

const { run } = useBrainAction();

const {
  data: wrappers,
  loading,
} = useBrainResource(async () => await devicesApi.list(), {
  initial: [] as DeviceWrapper[],
  failMsg: 'Failed to load devices',
});

const devices = computed(() =>
  wrappers.value.filter((w) => w.metadata?.kind === 'device'),
);

const revokingId = ref<string | null>(null);

async function revoke(device: DeviceWrapper): Promise<void> {
  revokingId.value = device.wrapper_id;
  const { ok } = await run(() => devicesApi.revoke(device.wrapper_id), {
    failMsg: 'Failed to revoke device',
    networkMsg: 'Failed to revoke device',
  });
  revokingId.value = null;
  if (ok) {
    const idx = wrappers.value.findIndex((w) => w.wrapper_id === device.wrapper_id);
    if (idx !== -1) wrappers.value.splice(idx, 1);
  }
}
</script>

<template>
  <div class="panel-header">
    <h2><Icon name="monitor-smartphone" :size="16" /> Devices</h2>
  </div>

  <LoadingSkeleton v-if="loading" class="loading" :rows="4" />

  <div v-else-if="devices.length === 0" class="empty-state">
    <div class="empty-icon">
      <Icon name="monitor-smartphone" :size="40" />
    </div>
    <h3>No devices are signed in.</h3>
  </div>

  <template v-else>
    <div v-for="device in devices" :key="device.wrapper_id" class="mcp-out-card">
      <div class="mcp-out-card-header">
        <span class="mcp-out-name">{{ device.name }}</span>
        <div class="mcp-out-card-actions">
          <button
            type="button"
            class="btn btn-danger"
            :disabled="revokingId === device.wrapper_id"
            @click="revoke(device)"
          >
            Revoke
          </button>
        </div>
      </div>
      <p class="mcp-out-host">
        Added {{ formatDate(device.created_at) }}
        · Last seen {{ device.last_seen_at ? formatDate(device.last_seen_at) : 'never' }}
      </p>
    </div>
  </template>
</template>
