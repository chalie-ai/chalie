import '@chalie/shared/styles/main.scss';
import 'virtual:icon-font.css';
import './styles/interface.scss';
import './styles/conversation.scss';
import './styles/rich-card-base.scss';
import { createApp } from 'vue';
import { createPinia } from 'pinia';
import { AuthError, HttpError, redirectToLogin, registerReplyFailureReporter } from '@chalie/shared';
import App from './App.vue';
import { system } from './api/system';
import type { AuthStatus } from './api/system';
import { useAccountStore } from '@chalie/shared';
import { registerAppContext } from './utils/turnDom';
import { showToast } from './utils/toast';

const pinia = createPinia();
const app = createApp(App).use(pinia);
registerAppContext(app);
registerReplyFailureReporter((message) => showToast(message));

for (const gesture of ['gesturestart', 'gesturechange']) {
  document.addEventListener(gesture, (event: Event) => event.preventDefault(), { passive: false });
}

async function signInGate(): Promise<boolean> {
  let status: AuthStatus;
  try {
    status = await system.authStatus();
  } catch (err) {
    if (err instanceof AuthError) {
      redirectToLogin();
      return false;
    }
    if (!(err instanceof HttpError)) return true;
    window.location.replace('/on-boarding/');
    return false;
  }
  if (!status.has_master_account) window.location.replace('/on-boarding/');
  else if (!status.has_session || status.vault_state === 'locked') redirectToLogin();
  else if (!status.has_providers) window.location.replace('/brain/');
  else {
    useAccountStore(pinia).setAccount(status.account ?? null);
    return true;
  }
  return false;
}

void signInGate().then((mayLoad) => {
  if (mayLoad) app.mount('#app');
});
