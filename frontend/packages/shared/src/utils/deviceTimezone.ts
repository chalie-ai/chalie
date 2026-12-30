import { api } from '../composables/useApiClient';

export function getDeviceTimezone(): string {
  return Intl.DateTimeFormat().resolvedOptions().timeZone;
}

export async function reportDeviceTimezone(): Promise<void> {
  try {
    await api.post('/health', { timezone: getDeviceTimezone() }, { redirectOnAuthError: false });
  } catch (err) {
    console.warn('[heartbeat] failed to send timezone:', err);
  }
}
