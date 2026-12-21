import { storeToRefs } from 'pinia';
import { useThemeStore } from '../stores/theme';

export function useTheme() {
  const store = useThemeStore();
  const { theme } = storeToRefs(store);
  const { preference } = storeToRefs(store);
  return { theme, preference, apply: store.apply, init: store.init };
}
