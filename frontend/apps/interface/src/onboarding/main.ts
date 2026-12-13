import '@chalie/shared/styles/main.scss';
import './onboarding.scss';
import { createApp } from 'vue';
import { createPinia } from 'pinia';
import OnboardingPage from './OnboardingPage.vue';
import { system } from '../api/system';

void (async () => {
  try {
    const status = await system.authStatus();
    if (status.has_master_account) {
      const next = new URLSearchParams(window.location.search).get('next');
      window.location.replace(next ? `/login/?next=${encodeURIComponent(next)}` : '/login/');
      return;
    }
  } catch {
  }
  createApp(OnboardingPage).use(createPinia()).mount('#app');
})();
