import { api } from '@chalie/shared';
import type { AuthAccount } from '@chalie/shared';

export interface AuthStatus {
  has_master_account: boolean;
  has_providers: boolean;
  has_session: boolean;
  vault_state: 'unlocked' | 'locked' | 'uninitialized';
  account?: AuthAccount | null;
}

export interface ReadyStatus {
  ready: boolean;
}

const NO_REDIRECT = { redirectOnAuthError: false } as const;

export type ThinkingLevel = 'none' | 'low' | 'medium' | 'high' | 'max' | 'swarm';

export interface ThreadSettings {
  provider_id: number | null;
  thinking_level: ThinkingLevel;
  thread_id: number | null;
}

interface ThreadSettingsEnvelope {
  success: true;
  result: ThreadSettings;
}

export const system = {
  authStatus(): Promise<AuthStatus> {
    return api.get('/api/auth/status', NO_REDIRECT);
  },

  async readyCheck(): Promise<ReadyStatus> {
    try {
      return { ready: Boolean((await api.get<ReadyStatus>('/ready', NO_REDIRECT))?.ready) };
    } catch {
      return { ready: false };
    }
  },

  heartbeat(payload: Record<string, unknown>): Promise<{ status: string; version: string }> {
    return api.post('/health', payload, NO_REDIRECT);
  },

  threadSettings(type: string, turnId: number): Promise<ThreadSettings> {
    return api.get<ThreadSettingsEnvelope>(`/api/threads/settings/${turnId}?type=${type}`).then((body) => body.result);
  },

  saveThreadSettings(type: string, turnId: number, settings: { provider_id: number; thinking_level: ThinkingLevel }): Promise<ThreadSettings> {
    return api.post<ThreadSettingsEnvelope>(`/api/threads/settings/${turnId}?type=${type}`, settings).then((body) => body.result);
  },
};
