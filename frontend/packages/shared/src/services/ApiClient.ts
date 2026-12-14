import { clearTokens, getAccessToken, isAppMode } from './authTokens';
import type { GetHost } from './types';

export class AuthError extends Error {
  constructor() {
    super('AUTH');
    this.name = 'AuthError';
  }
}

export class HttpError extends Error {
  constructor(
    public readonly status: number,
    public readonly error?: string,
    public readonly body?: unknown,
  ) {
    super(`HTTP ${status}`);
    this.name = 'HttpError';
  }
}

export interface RequestOpts {
  redirectOnAuthError?: boolean;
}

export function redirectToLogin(): void {
  const next = window.location.pathname + window.location.search;
  window.location.replace('/login/?next=' + encodeURIComponent(next));
}

let authErrorFired = false;

function withAuth(init: RequestInit | undefined, token: string | null): RequestInit {
  const headers = new Headers(init?.headers);
  if (token) headers.set('Authorization', `Bearer ${token}`);
  return { ...init, headers };
}

async function errorField(res: Response): Promise<string | undefined> {
  const body = await res.json().catch(() => null);
  return body &&
    typeof body === 'object' &&
    typeof (body as { error?: unknown }).error === 'string'
    ? (body as { error: string }).error
    : undefined;
}

export async function authedFetch(
  input: string,
  init?: RequestInit,
  opts?: RequestOpts,
): Promise<Response> {
  const token = await getAccessToken();
  let res = await fetch(input, withAuth(init, token));
  if (res.status !== 401) return res;
  const kind = await errorField(res);
  if (kind === 'invalid_token') {
    const fresh = await getAccessToken(token ?? undefined);
    if (fresh !== null) res = await fetch(input, withAuth(init, fresh));
  }
  if (res.status === 401) {
    if (!isAppMode()) clearTokens();
    if ((opts?.redirectOnAuthError ?? true) && !authErrorFired) {
      authErrorFired = true;
      redirectToLogin();
    }
    throw new AuthError();
  }
  return res;
}

export class ApiClient {
  constructor(private readonly getHost: GetHost) {}

  private buildUrl(path: string): string {
    const host = this.getHost();
    return host ? host.replace(/\/$/, '') + path : path;
  }

  private async throwHttp(res: Response): Promise<never> {
    const body = await res.json().catch(() => null);
    const msg =
      body &&
      typeof body === 'object' &&
      'error' in body &&
      typeof (body as { error?: unknown }).error === 'string'
        ? (body as { error: string }).error
        : undefined;
    throw new HttpError(res.status, msg, body ?? undefined);
  }

  private async request<T>(path: string, init?: RequestInit, opts?: RequestOpts): Promise<T> {
    const res = await authedFetch(
      this.buildUrl(path),
      { ...init, headers: { 'Content-Type': 'application/json', ...init?.headers } },
      opts,
    );
    if (!res.ok) return this.throwHttp(res);
    if (res.status === 204) return undefined as T;
    return (await res.json()) as T;
  }

  get<T>(path: string, opts?: RequestOpts): Promise<T> {
    return this.request<T>(path, undefined, opts);
  }
  post<T>(path: string, body?: unknown, opts?: RequestOpts): Promise<T> {
    return this.request<T>(path, { method: 'POST', body: JSON.stringify(body ?? {}) }, opts);
  }
  put<T>(path: string, body?: unknown, opts?: RequestOpts): Promise<T> {
    return this.request<T>(path, { method: 'PUT', body: JSON.stringify(body ?? {}) }, opts);
  }
  async del<T>(path: string, opts?: RequestOpts): Promise<T> {
    const res = await authedFetch(
      this.buildUrl(path),
      { method: 'DELETE', headers: { 'Content-Type': 'application/json' } },
      opts,
    );
    if (!res.ok) return this.throwHttp(res);
    return (await res.json().catch(() => ({}))) as T;
  }

  async upload<T>(path: string, formData: FormData, opts?: RequestOpts): Promise<T> {
    const res = await authedFetch(this.buildUrl(path), { method: 'POST', body: formData }, opts);
    if (!res.ok) return this.throwHttp(res);
    return await res.json();
  }

  async putForm<T>(path: string, formData: FormData, opts?: RequestOpts): Promise<T> {
    const res = await authedFetch(this.buildUrl(path), { method: 'PUT', body: formData }, opts);
    if (!res.ok) return this.throwHttp(res);
    return await res.json();
  }

  async download(path: string, body?: unknown, opts?: RequestOpts): Promise<Response> {
    return authedFetch(
      this.buildUrl(path),
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(body ?? {}),
      },
      opts,
    );
  }

  health(): Promise<{ status: string } | null> {
    return authedFetch(this.buildUrl('/health'))
      .then((r) => r.json())
      .catch(() => null);
  }
  getSetting(key: string): Promise<{ key: string; value: string | null }> {
    return this.get(`/api/system/settings/${encodeURIComponent(key)}`);
  }
}