import '@chalie/shared/styles/main.scss';
import '@chalie/shared/styles/auth.css';
import { createApp } from 'vue';
import { createPinia } from 'pinia';
import { blockPinchZoom, getAccessToken } from '@chalie/shared';
import LoginPage from './LoginPage.vue';
import { getNextDest } from './nextDest';
import { appAuthParams, handoffToApp } from './appHandoff';
import { system } from '../api/system';

blockPinchZoom();

void (async () => {
  const params = appAuthParams();
  const status = await system.authStatus().catch(() => null);
  if (params) {
    if (status && !status.has_master_account) {
      window.location.replace('/on-boarding/' + window.location.search);
      return;
    }
    const token = await getAccessToken().catch(() => null);
    if (token && status?.has_session && status.vault_state === 'unlocked') {
      try {
        await handoffToApp(params);
        return;
      } catch {
      }
    }
  } else if (status?.has_session && status.vault_state === 'unlocked') {
    window.location.replace(getNextDest());
    return;
  }
  createApp(LoginPage).use(createPinia()).mount('#app');
})();