import '@chalie/shared/styles/main.scss';
import 'virtual:icon-font.css';
import './styles/brain.scss';
import { createApp } from 'vue';
import { createPinia } from 'pinia';
import { registerReplyFailureReporter } from '@chalie/shared';
import App from './App.vue';
import { authGateRedirected, router } from './router';
import { useToast } from './composables/useToast';

const app = createApp(App).use(createPinia()).use(router);
registerReplyFailureReporter((message) => useToast().show(message, 'error'));

router.isReady().finally(() => {
  if (!authGateRedirected()) app.mount('#app');
});
