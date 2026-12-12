import { api } from '@chalie/shared';

interface ListingEnvelope<T> {
  success: true;
  result: T[];
  pagination: { page: number; limit: number; total: number };
}

export async function fetchAllPages<T>(path: string, limit = 100): Promise<T[]> {
  const rows: T[] = [];
  for (let page = 1; ; page++) {
    const query = new URLSearchParams({ page: String(page), limit: String(limit) });
    const body = await api.get<ListingEnvelope<T>>(`${path}?${query.toString()}`);
    rows.push(...body.result);
    if (body.result.length === 0 || rows.length >= body.pagination.total) return rows;
  }
}
