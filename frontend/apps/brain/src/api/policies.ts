import { api } from '@chalie/shared';
import { fetchAllPages, type ListingEnvelope } from './paginate';

export interface PolicyRow {
  channel: string;
  permission: string;
  setting: string;
  label?: string;
  group?: string;
}

export interface BlockedEntry {
  action_id: string;
  context: string;
  reason: string;
  created_at: string;
  [key: string]: unknown;
}

export interface PolicyUpdate {
  channel: string;
  permission: string;
  setting: string;
}

function accountSuffix(account?: number): string {
  return account == null ? '' : `?account=${encodeURIComponent(String(account))}`;
}

function accountParams(account?: number): Record<string, string> | undefined {
  return account == null ? undefined : { account: String(account) };
}

export const policies = {
  list(account?: number): Promise<PolicyRow[]> {
    return fetchAllPages<PolicyRow>('/api/policies/all', accountParams(account));
  },

  async blocked(account?: number): Promise<BlockedEntry[]> {
    const body = await api.get<ListingEnvelope<BlockedEntry>>(
      `/api/policies/blocked${accountSuffix(account)}`,
    );
    return body.result;
  },

  async update(body: PolicyUpdate, account?: number): Promise<void> {
    await api.post(`/api/policies/-1${accountSuffix(account)}`, body);
  },
};
