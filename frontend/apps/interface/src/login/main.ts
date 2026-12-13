import '@chalie/shared/styles/main.scss';
import '@chalie/shared/styles/auth.css';
import { createApp } from 'vue';
import { createPinia } from 'pinia';
import LoginPage from './LoginPage.vue';
import { getNextDest } from './nextDest';
import { system } from '../api/system';

void (async () => {
  const status = await system.authStatus().catch(() => null);
  if (status?.has_session && status.vault_state === 'unlocked') {
    window.location.replace(getNextDest());
    return;
  }
  createApp(LoginPage).use(createPinia()).mount('#app');
})();
