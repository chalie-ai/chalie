import { api } from '@chalie/shared';
import { fetchAllPages } from './paginate';

export interface DeviceWrapper {
  id: string;
  wrapper_id: string;
  name: string;
  metadata: Record<string, unknown>;
  created_at: string;
  last_seen_at: string | null;
}

export const devices = {
  list(): Promise<DeviceWrapper[]> {
    return fetchAllPages<DeviceWrapper>('/api/wrappers/all');
  },

  async revoke(wrapperId: string): Promise<void> {
    await api.del(`/api/wrappers/${wrapperId}`);
  },
};
