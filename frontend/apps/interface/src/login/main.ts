import '@chalie/shared/styles/main.scss';
import '@chalie/shared/styles/auth.css';
import { createApp } from 'vue';
import { createPinia } from 'pinia';
import LoginPage from './LoginPage.vue';
import { system } from '../api/system';

void (async () => {
  const status = await system.authStatus().catch(() => null);
  if (status?.has_session) {
    window.location.replace('/');
    return;
  }
  createApp(LoginPage).use(createPinia()).mount('#app');
})();
