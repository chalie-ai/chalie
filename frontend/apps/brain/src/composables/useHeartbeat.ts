import { AuthError, reportDeviceTimezone } from '@chalie/shared';
import { system } from '../api';

let _intervalId: ReturnType<typeof setInterval> | null = null;
let _redirected = false;

function _markSignedOut(): void {
  _redirected = true;
  stop();
  window.location.replace(
    '/login/?next=' +
      encodeURIComponent(window.location.pathname + window.location.search),
  );
}

async function _checkSession(): Promise<void> {
  if (_redirected) return;
  try {
    const data = await system.authStatus();
    if (data.has_master_account && (!data.has_session || data.vault_state === 'locked')) {
      _markSignedOut();
    }
  } catch (e) {
    if (e instanceof AuthError) {
      _markSignedOut();
    }
  }
}

function _onVisibility(): void {
  if (document.visibilityState === 'visible') {
    void _checkSession();
  }
}

function start(): void {
  if (_intervalId !== null) return;
  void reportDeviceTimezone();
  _intervalId = setInterval(() => void _checkSession(), 5 * 60 * 1000);
  document.addEventListener('visibilitychange', _onVisibility);
}

function stop(): void {
  if (_intervalId !== null) {
    clearInterval(_intervalId);
    _intervalId = null;
  }
  document.removeEventListener('visibilitychange', _onVisibility);
}

export function useHeartbeat() {
  return { start, stop };
}
