import { api } from '@chalie/shared';
import { fetchAllPages } from './paginate';

export interface Account {
  id: string | number;
  username: string;
  name: string | null;
  gender: string | null;
  dob: string | null;
  avatar: string;
  uploaded_avatar: string | null;
  active: boolean;
  is_master: boolean;
  provider_ids: number[];
  created_at: string | null;
}

export interface AccountInput {
  username: string;
  name: string | null;
  gender: string | null;
  dob: string | null;
  avatar: string | null;
}

export interface CreatedAccount extends Account {
  password: string;
}

interface SingleEnvelope<T> {
  success: true;
  result: T;
}

export const accounts = {
  list(): Promise<Account[]> {
    return fetchAllPages<Account>('/api/accounts/all');
  },

  async get(id: string | number): Promise<Account> {
    const body = await api.get<SingleEnvelope<Account>>(`/api/accounts/${id}`);
    return body.result;
  },

  async create(input: AccountInput): Promise<CreatedAccount> {
    const body = await api.post<SingleEnvelope<CreatedAccount>>('/api/accounts/-1', input);
    return body.result;
  },

  async update(id: string | number, input: AccountInput): Promise<Account> {
    const body = await api.post<SingleEnvelope<Account>>(`/api/accounts/${id}`, input);
    return body.result;
  },

  async setProviders(id: string | number, providerIds: number[]): Promise<Account> {
    const body = await api.post<SingleEnvelope<Account>>(`/api/accounts/providers/${id}`, {
      provider_ids: providerIds,
    });
    return body.result;
  },

  async remove(id: string | number): Promise<void> {
    await api.del(`/api/accounts/${id}`);
  },

  async newPassword(id: string | number): Promise<{ password: string }> {
    const body = await api.post<SingleEnvelope<{ password: string }>>(
      `/api/accounts/password/${id}`,
    );
    return body.result;
  },

  async deactivate(id: string | number): Promise<void> {
    await api.post(`/api/accounts/deactivate/${id}`);
  },

  async reactivate(id: string | number): Promise<void> {
    await api.post(`/api/accounts/reactivate/${id}`);
  },

  async uploadAvatar(id: string | number, blob: Blob): Promise<{ avatar: string }> {
    const formData = new FormData();
    formData.append('file', blob, 'avatar.png');
    const body = await api.upload<SingleEnvelope<{ avatar: string }>>(
      `/api/accounts/avatar/${id}`,
      formData,
    );
    return body.result;
  },
};