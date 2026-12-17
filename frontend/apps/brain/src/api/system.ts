import { api } from '@chalie/shared';
import type { AuthAccount } from '@chalie/shared';

export interface AuthStatus {
  has_master_account: boolean;
  has_providers: boolean;
  has_session: boolean;
  vault_state: 'unlocked' | 'locked' | 'uninitialized';
  has_vision_provider: boolean;
  account?: AuthAccount | null;
}

export interface NetworkConfig {
  deployment_domain: string;
  ssl_enabled: boolean;
  ssl_cert_present: boolean;
}

export interface NetworkSaveResult {
  ssl_enabled: boolean;
  restarting: boolean;
}

interface SingleEnvelope<T> {
  success: true;
  result: T;
}

export interface AutoArchiveWindow {
  days: number | null;
}

export interface NetworkSavePayload {
  deployment_domain: string;
  ssl_enabled: boolean;
  ssl_cert?: File;
  ssl_key?: File;
}

export const system = {
  authStatus(): Promise<AuthStatus> {
    return api.get('/api/auth/status', { redirectOnAuthError: false });
  },

  getNetwork(): Promise<NetworkConfig> {
    return api.get('/api/system/network');
  },

  async saveNetwork(payload: NetworkSavePayload): Promise<NetworkSaveResult> {
    const form = new FormData();
    form.append('deployment_domain', payload.deployment_domain);
    form.append('ssl_enabled', String(payload.ssl_enabled));
    if (payload.ssl_cert) form.append('ssl_cert', payload.ssl_cert);
    if (payload.ssl_key) form.append('ssl_key', payload.ssl_key);
    return api.putForm<NetworkSaveResult>('/api/system/network', form);
  },

  async getAutoArchive(): Promise<number | null> {
    const res = await api.get<SingleEnvelope<AutoArchiveWindow>>('/api/settings/auto-archive');
    return res.result.days;
  },

  async setAutoArchive(days: number | null): Promise<number | null> {
    const res = await api.post<SingleEnvelope<AutoArchiveWindow>>('/api/settings/auto-archive', {
      days,
    });
    return res.result.days;
  },
};
