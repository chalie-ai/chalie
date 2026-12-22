import { api } from '@chalie/shared';

export interface MemoryPointer {
  id: number;
  happened_on: string;
  line: string;
}

export interface MemoryRecord {
  id: number;
  happened_on: string;
  line: string;
  body: string;
  keywords: string[];
  links_out: MemoryPointer[];
  linked_from: MemoryPointer[];
}

export interface MemoryResponse {
  rows: MemoryRecord[];
  has_more: boolean;
  generated_at: string;
}

export interface Tool {
  tool_name: string;
  count?: number | null;
  last_used_at?: string | null;
  [key: string]: unknown;
}

export interface WorldTelemetry {
  device?: { class?: string; platform?: string; screen_w?: number; screen_h?: number } | null;
  battery?: { level?: number; charging?: boolean } | null;
  location_name?: string | null;
  timezone?: string | null;
  network?: { effective_type?: string; [k: string]: unknown } | null;
  preferences?: { color_scheme?: string; [k: string]: unknown } | null;
  [k: string]: unknown;
}

export interface WorldState {
  inputs?: {
    telemetry?: WorldTelemetry | null;
    signals?: Record<string, { label?: string; [k: string]: unknown }> | null;
    bg_processes?: (string | Record<string, unknown>)[] | null;
    [k: string]: unknown;
  } | null;
  rendered?: string | null;
  [key: string]: unknown;
}

export interface Personality {
  tuple: [number, number, number, number, number];
  voice: string;
}

interface SingleEnvelope<T> {
  success: true;
  result: T;
}

export interface ErrorEntry {
  time?: string | null;
  timestamp?: string | null;
  message?: string;
  [key: string]: unknown;
}

export interface UsageSummary {
  total_tokens?: number;
  cache_hit_pct?: number | null;
  tokens_today?: number;
  most_active_model?: string;
  [key: string]: unknown;
}

export interface UsageEntry {
  bucket: string;
  model?: string | null;
  tokens_input?: number;
  tokens_output?: number;
  tokens_cache?: number;
  [key: string]: unknown;
}

export interface UsageResponse {
  generated_at: string;
  periods: string[];
  summary?: UsageSummary | null;
  entries?: UsageEntry[] | null;
  [key: string]: unknown;
}

export const cognition = {
  memory(params: { offset?: number; q?: string }): Promise<MemoryResponse> {
    const p = new URLSearchParams();
    if (params.offset != null) p.set('offset', String(params.offset));
    if (params.q) p.set('q', params.q);
    return api.get(`/api/system/observability/records?${p.toString()}`);
  },

  tools(): Promise<{ tools: Tool[] }> {
    return api.get('/api/system/observability/tools');
  },

  worldState(): Promise<WorldState> {
    return api.get('/api/system/observability/world-state');
  },

  async personality(): Promise<Personality> {
    const res = await api.get<SingleEnvelope<Personality>>('/api/settings/personality');
    return res.result;
  },

  async setPersonality(data: Partial<Personality>): Promise<Personality> {
    const res = await api.post<SingleEnvelope<Personality>>('/api/settings/personality', data);
    return res.result;
  },

  errors(): Promise<{ errors: ErrorEntry[] }> {
    return api.get('/api/system/observability/errors');
  },

  tokenUsage(window: string = 'day', account?: string): Promise<UsageResponse> {
    const p = new URLSearchParams({ window });
    if (account) p.set('account', account);
    return api.get(`/api/system/observability/token-usage?${p.toString()}`);
  },
};
