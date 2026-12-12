import { api } from '@chalie/shared';

/** Response from GET /auth/status. */
export interface AuthStatus {
  has_master_account: boolean;
  has_providers: boolean;
  has_session: boolean;
  vault_state: 'unlocked' | 'locked' | 'uninitialized';
  has_vision_provider: boolean;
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

/** The envelope an Action route answers with when it returns a single item. */
interface SingleEnvelope<T> {
  success: true;
  result: T;
}

/** What /api/settings/auto-archive carries: the idle window in days, or null when off. */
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
  /**
   * GET /auth/status — used by the router auth gate.
   * Opts out of the client's redirect-on-401: the gate inspects the result to
   * decide where to route, rather than treating a 401 as session expiry.
   */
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

  /**
   * GET /api/settings/auto-archive — how long a chat thread may sit with nothing
   * happening before Chalie archives it, or null when the sweep is off. Off is
   * the setting row's absence rather than a zero, so there is nothing to map.
   */
  async getAutoArchive(): Promise<number | null> {
    const res = await api.get<SingleEnvelope<AutoArchiveWindow>>('/api/settings/auto-archive');
    return res.result.days;
  },

  /**
   * POST /api/settings/auto-archive — one of the seven windows, or null to stop
   * sweeping and remove the row. Anything else is the backend's 422.
   */
  async setAutoArchive(days: number | null): Promise<number | null> {
    const res = await api.post<SingleEnvelope<AutoArchiveWindow>>('/api/settings/auto-archive', {
      days,
    });
    return res.result.days;
  },
};
