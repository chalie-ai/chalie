import { fetchAllPages } from './pagination';

export interface Provider {
  id: number;
  name: string;
  model: string;
  context_window: number | null;
  attach_limit: number;
  image_limit: number;
}

export const providers = {
  async all(): Promise<Provider[]> {
    return fetchAllPages<Provider>('/api/providers/all');
  },
};
