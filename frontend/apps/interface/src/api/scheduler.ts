import { api } from '@chalie/shared';

export interface SchedulerTurn {
  thread_id: number;
  gist: string | null;
  preview: string;
  minute: string;
  hour: string;
  day: string;
  month: string;
  weekday: string;
}

interface ListingEnvelope<T> {
  success: true;
  result: T[];
  pagination: { page: number; limit: number; total: number };
}

export const scheduler = {
  async turns(): Promise<SchedulerTurn[]> {
    const body = await api.get<ListingEnvelope<SchedulerTurn>>('/api/scheduler/turns');
    return body.result;
  },
};
