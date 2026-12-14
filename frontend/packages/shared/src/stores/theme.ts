import { defineStore } from 'pinia';

export type Theme = 'light' | 'dark';
const THEME_KEY = 'chalie-theme';

function systemTheme(): Theme {
  return globalThis.matchMedia?.('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
}

function applyThemeColor(): void {
  const color = getComputedStyle(document.documentElement).getPropertyValue('--surface').trim();
  if (!color) return;
  let meta = document.querySelector<HTMLMetaElement>('meta[name="theme-color"]');
  if (!meta) {
    meta = document.createElement('meta');
    meta.setAttribute('name', 'theme-color');
    document.head.appendChild(meta);
  }
  meta.setAttribute('content', color);
}

export const useThemeStore = defineStore('theme', {
  state: () => ({ theme: ((document.documentElement.dataset.theme as Theme) || 'dark') as Theme }),
  actions: {
    setTheme(t: Theme) {
      this.theme = t;
      document.documentElement.dataset.theme = t;
      applyThemeColor();
      try {
        localStorage.setItem(THEME_KEY, t);
      } catch {}
    },
    toggle() {
      this.setTheme(this.theme === 'dark' ? 'light' : 'dark');
    },
    init() {
      let saved: string | null = null;
      try {
        saved = localStorage.getItem(THEME_KEY);
      } catch {}
      this.setTheme(saved === 'light' || saved === 'dark' ? (saved as Theme) : systemTheme());
    },
  },
});
