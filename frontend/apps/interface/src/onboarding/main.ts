import '@chalie/shared/styles/main.scss';
import './onboarding.scss';
import { createApp } from 'vue';
import { createPinia } from 'pinia';
import OnboardingPage from './OnboardingPage.vue';
import { system } from '../api/system';
import { blockPinchZoom } from '@chalie/shared';

blockPinchZoom();

void (async () => {
  try {
    const status = await system.authStatus();
    if (status.has_master_account) {
      window.location.replace('/login/' + window.location.search);
      return;
    }
  } catch {
  }
  createApp(OnboardingPage).use(createPinia()).mount('#app');
})();