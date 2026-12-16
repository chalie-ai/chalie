import '@chalie/shared/styles/main.scss';
import 'virtual:icon-font.css';
import './styles/brain.scss';
import { createApp } from 'vue';
import { createPinia } from 'pinia';
import App from './App.vue';
import { authGateRedirected, router } from './router';

const app = createApp(App).use(createPinia()).use(router);

router.isReady().finally(() => {
  if (!authGateRedirected()) app.mount('#app');
});
