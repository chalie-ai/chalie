import { api } from '@chalie/shared';
import { fetchAllPages } from './paginate';

export interface Provider {
  id: number;
  name: string;
  platform: string;
  model: string | null;
  host: string | null;
  supports_vision: boolean;
  image_limit: number;
  video_limit: number;
  attach_limit: number;
  decrypt_failed?: boolean;
  role?: string | null;
  context_window: number | null;
}

export interface CatalogRegion {
  label: string;
  host: string;
}

export type CatalogGroup = 'frontier' | 'hosted' | 'local' | 'other';

export interface CatalogEntry {
  id: string;
  name: string;
  platform: string;
  group: CatalogGroup;
  description: string;
  aliases: string[];
  host: string;
  needs_key: boolean;
  needs_host: boolean;
  regions: CatalogRegion[];
}

export interface ProviderRole {
  provider: Provider | null;
  source: string;
}

export interface ModelInfo {
  id: string;
  display_name: string | null;
  context_window?: number | null;
}

export interface ProviderInput {
  name: string;
  platform: string;
  model: string;
  host?: string;
  api_key?: string;
  context_window?: number | null;
}

interface SingleEnvelope<T> {
  success: true;
  result: T;
}

export const providers = {
  list(): Promise<Provider[]> {
    return fetchAllPages<Provider>('/api/providers/all');
  },

  async getSelected(): Promise<ProviderRole> {
    const res = await api.get<SingleEnvelope<ProviderRole>>('/api/providers/selected');
    return res.result;
  },

  async setSelected(providerId: number): Promise<ProviderRole> {
    const res = await api.post<SingleEnvelope<ProviderRole>>('/api/providers/selected', {
      provider_id: providerId,
    });
    return res.result;
  },

  getCatalog(): Promise<CatalogEntry[]> {
    return fetchAllPages<CatalogEntry>('/api/providers/catalog');
  },

  async getVision(): Promise<ProviderRole> {
    const res = await api.get<SingleEnvelope<ProviderRole>>('/api/providers/vision');
    return res.result;
  },

  async setVision(providerId: number | null): Promise<ProviderRole> {
    const res = await api.post<SingleEnvelope<ProviderRole>>('/api/providers/vision', {
      provider_id: providerId,
    });
    return res.result;
  },

  async getVideo(): Promise<ProviderRole> {
    const res = await api.get<SingleEnvelope<ProviderRole>>('/api/providers/video');
    return res.result;
  },

  async setVideo(providerId: number | null): Promise<ProviderRole> {
    const res = await api.post<SingleEnvelope<ProviderRole>>('/api/providers/video', {
      provider_id: providerId,
    });
    return res.result;
  },

  async getDelegate(): Promise<ProviderRole> {
    const res = await api.get<SingleEnvelope<ProviderRole>>('/api/providers/delegate');
    return res.result;
  },

  async setDelegate(providerId: number | null): Promise<ProviderRole> {
    const res = await api.post<SingleEnvelope<ProviderRole>>('/api/providers/delegate', {
      provider_id: providerId,
    });
    return res.result;
  },

  async create(input: ProviderInput): Promise<Provider> {
    const res = await api.post<SingleEnvelope<Provider>>('/api/providers/-1', input);
    return res.result;
  },

  async update(id: number, input: Partial<ProviderInput>): Promise<Provider> {
    const res = await api.post<SingleEnvelope<Provider>>(`/api/providers/${id}`, input);
    return res.result;
  },

  delete(id: number): Promise<unknown> {
    return api.del(`/api/providers/${id}`);
  },

  async getApiKey(id: number): Promise<string> {
    const res = await api.get<SingleEnvelope<{ id: number; api_key: string | null }>>(
      `/api/providers/api-key/${id}`,
    );
    return res.result.api_key ?? '';
  },

  async listModels(body: {
    platform: string;
    host?: string;
    api_key?: string;
    provider_id?: number;
  }): Promise<{ models: ModelInfo[]; error?: string | null }> {
    const res = await api.post<SingleEnvelope<{ models: ModelInfo[]; error?: string | null }>>(
      '/api/providers/list-models',
      body,
    );
    return res.result;
  },
};
