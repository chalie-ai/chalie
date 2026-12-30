import { api, getAccessToken, getHost } from '@chalie/shared';
import type { AskOrigin } from '@chalie/shared';
import type { SingleEnvelope } from './conversation';

export interface BrowserCertificateError {
  host: string;
  port: number;
  error: string;
  url: string;
}

export interface BrowserTab {
  id: string;
  url: string;
  title: string;
  opener: 'chalie' | 'user';
  origin: AskOrigin | null;
  certificate_error: BrowserCertificateError | null;
}

export type BrowserHistoryAction = 'back' | 'forward' | 'reload';

export interface BrowserTabList {
  tabs: BrowserTab[];
  max_tabs: number;
}

export const browser = {
  async tabs(): Promise<BrowserTabList> {
    const body = await api.get<SingleEnvelope<BrowserTabList>>('/api/browser/tabs');
    return body.result;
  },

  async open(url?: string): Promise<BrowserTab> {
    const body = await api.post<SingleEnvelope<{ tab: BrowserTab }>>(
      '/api/browser/tabs',
      url ? { url } : undefined,
    );
    return body.result.tab;
  },

  async close(tabId: string): Promise<void> {
    await api.del(`/api/browser/tabs/${encodeURIComponent(tabId)}`);
  },

  async navigate(tabId: string, url: string): Promise<void> {
    await api.post(`/api/browser/navigate/${encodeURIComponent(tabId)}`, { url });
  },

  async history(tabId: string, action: BrowserHistoryAction): Promise<void> {
    await api.post(`/api/browser/history/${encodeURIComponent(tabId)}`, { action });
  },

  async proceed(tabId: string, host: string, port: number): Promise<void> {
    await api.post(`/api/browser/proceed/${encodeURIComponent(tabId)}`, { host, port });
  },

  async streamUrl(tabId: string): Promise<string> {
    const token = await getAccessToken();
    if (!token) throw new Error('No access token for the browser stream');
    const base = getHost().replace(/\/$/, '') || globalThis.location.origin;
    const path = `/ws/browser/${encodeURIComponent(tabId)}`;
    return `${base.replace(/^http/, 'ws')}${path}?access_token=${encodeURIComponent(token)}`;
  },
};