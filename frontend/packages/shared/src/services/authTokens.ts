import { ref } from 'vue';
import { getHost } from '../config/host';

export interface TokenResponse {
  access_token: string;
  token_type: string;
  expires_in: number;
  refresh_token: string;
  vault_state?: 'unlocked' | 'locked' | 'uninitialized';
}

const ACCESS_TOKEN_KEY = 'chalie.access_token';
const ACCESS_EXPIRES_AT_KEY = 'chalie.access_expires_at';
const REFRESH_TOKEN_KEY = 'chalie.refresh_token';
const REFRESH_LOCK_NAME = 'chalie-token-refresh';
const EXPIRY_MARGIN_MS = 30_000;
const PROACTIVE_REFRESH_AHEAD_MS = 60_000;
const URL_TOKEN_PREFIXES = ['/api/files/preview/', '/api/tool-calls/image/', '/artifacts/'];

const tokenVersion = ref(0);

let lastAccessToken: string | null = null;
let inflightRefresh: Promise<string | null> | null = null;
let proactiveTimer: ReturnType<typeof setTimeout> | null = null;

function storageGet(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function storageSet(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
  }
}

function storageRemove(key: string): void {
  try {
    localStorage.removeItem(key);
  } catch {
  }
}

export function isAppMode(): boolean {
  return typeof window.chalieApp?.accessToken === 'function';
}

export function saveTokens(resp: TokenResponse): void {
  if (isAppMode()) return;
  lastAccessToken = resp.access_token;
  tokenVersion.value++;
  storageSet(ACCESS_TOKEN_KEY, resp.access_token);
  storageSet(ACCESS_EXPIRES_AT_KEY, String(Date.now() + resp.expires_in * 1000));
  storageSet(REFRESH_TOKEN_KEY, resp.refresh_token);
  scheduleProactiveRefresh();
}

export function clearTokens(): void {
  lastAccessToken = null;
  tokenVersion.value++;
  storageRemove(ACCESS_TOKEN_KEY);
  storageRemove(ACCESS_EXPIRES_AT_KEY);
  storageRemove(REFRESH_TOKEN_KEY);
  scheduleProactiveRefresh();
}

export function currentAccessToken(): string | null {
  if (isAppMode()) return lastAccessToken;
  return storageGet(ACCESS_TOKEN_KEY);
}

export function currentRefreshToken(): string | null {
  if (isAppMode()) return null;
  return storageGet(REFRESH_TOKEN_KEY);
}

function storedAccessTokenValid(rejected?: string): string | null {
  const token = storageGet(ACCESS_TOKEN_KEY);
  if (!token || token === rejected) return null;
  const expiresAt = Number(storageGet(ACCESS_EXPIRES_AT_KEY));
  if (!Number.isFinite(expiresAt) || expiresAt - Date.now() <= EXPIRY_MARGIN_MS) return null;
  return token;
}

async function refreshTokens(): Promise<string | null> {
  const refreshToken = storageGet(REFRESH_TOKEN_KEY);
  if (!refreshToken) return null;
  const base = getHost().replace(/\/$/, '');
  const res = await fetch(`${base}/api/auth/token`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ grant_type: 'refresh_token', refresh_token: refreshToken }),
  });
  if (res.status === 400) {
    clearTokens();
    return null;
  }
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  const resp = (await res.json()) as TokenResponse;
  saveTokens(resp);
  return resp.access_token;
}

function refreshOnce(rejected?: string): Promise<string | null> {
  if (inflightRefresh) return inflightRefresh;
  const pending = (async () => {
    const fresh = storedAccessTokenValid(rejected);
    if (fresh) return fresh;
    return refreshTokens();
  })();
  inflightRefresh = pending;
  const clear = (): void => {
    if (inflightRefresh === pending) inflightRefresh = null;
  };
  void pending.then(clear, clear);
  return pending;
}

function forceProactiveRefresh(): void {
  const current = storageGet(ACCESS_TOKEN_KEY);
  if (!current) return;
  void getAccessToken(current).then(scheduleProactiveRefresh, () => {});
}

function scheduleProactiveRefresh(): void {
  if (proactiveTimer !== null) {
    clearTimeout(proactiveTimer);
    proactiveTimer = null;
  }
  if (isAppMode()) return;
  if (!storageGet(ACCESS_TOKEN_KEY)) return;
  const expiresAt = Number(storageGet(ACCESS_EXPIRES_AT_KEY));
  if (!Number.isFinite(expiresAt)) return;
  const delay = expiresAt - PROACTIVE_REFRESH_AHEAD_MS - Date.now();
  if (delay <= 0) {
    if (typeof document === 'undefined' || document.visibilityState === 'visible') {
      forceProactiveRefresh();
    }
    return;
  }
  proactiveTimer = setTimeout(() => {
    proactiveTimer = null;
    if (typeof document !== 'undefined' && document.visibilityState !== 'visible') return;
    forceProactiveRefresh();
  }, delay);
}

function onVisibilityChange(): void {
  if (typeof document === 'undefined' || document.visibilityState !== 'visible') return;
  scheduleProactiveRefresh();
}

function onStorageChange(event: StorageEvent): void {
  if (
    event.key !== null &&
    event.key !== ACCESS_TOKEN_KEY &&
    event.key !== ACCESS_EXPIRES_AT_KEY &&
    event.key !== REFRESH_TOKEN_KEY
  ) {
    return;
  }
  lastAccessToken = storageGet(ACCESS_TOKEN_KEY);
  tokenVersion.value++;
  scheduleProactiveRefresh();
}

export async function getAccessToken(rejected?: string): Promise<string | null> {
  if (isAppMode()) {
    const token = await window.chalieApp!.accessToken!(rejected);
    lastAccessToken = token;
    tokenVersion.value++;
    return token;
  }
  const valid = storedAccessTokenValid(rejected);
  if (valid) return valid;
  if (navigator.locks) return navigator.locks.request(REFRESH_LOCK_NAME, () => refreshOnce(rejected));
  return refreshOnce(rejected);
}

export function withAccessToken(url: string): string {
  void tokenVersion.value;
  const token = currentAccessToken();
  if (!token) return url;
  let parsed: URL;
  try {
    parsed = new URL(url, globalThis.location.origin);
  } catch {
    return url;
  }
  if (parsed.origin !== globalThis.location.origin) return url;
  if (!URL_TOKEN_PREFIXES.some((prefix) => parsed.pathname.startsWith(prefix))) return url;
  parsed.searchParams.set('access_token', token);
  if (url.startsWith('/') && !url.startsWith('//')) {
    return `${parsed.pathname}${parsed.search}`;
  }
  return parsed.toString();
}

if (typeof document !== 'undefined') {
  document.addEventListener('visibilitychange', onVisibilityChange);
  globalThis.addEventListener('storage', onStorageChange);
  scheduleProactiveRefresh();
}