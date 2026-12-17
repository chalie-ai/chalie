import { getHost } from '../config/host';
import { redirectToLogin } from './ApiClient';
import { clearTokens, currentRefreshToken, isAppMode } from './authTokens';

export async function logout(): Promise<void> {
  if (isAppMode()) {
    clearTokens();
    redirectToLogin();
    return;
  }
  const refreshToken = currentRefreshToken();
  if (refreshToken) {
    const base = getHost().replace(/\/$/, '');
    await fetch(`${base}/api/auth/logout`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ refresh_token: refreshToken }),
    }).catch(() => null);
  }
  clearTokens();
  window.location.replace('/login/');
}