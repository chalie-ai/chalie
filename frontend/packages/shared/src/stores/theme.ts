import { defineStore } from 'pinia';

export type Theme = 'light' | 'dark';
export type ThemePreference = 'system' | Theme;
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
  state: () => ({
    preference: 'system' as ThemePreference,
    theme: ((document.documentElement.dataset.theme as Theme) || 'dark') as Theme,
  }),
  actions: {
    apply(preference: ThemePreference): void {
      this.preference = preference;
      this.resolve();
      try {
        localStorage.setItem(THEME_KEY, preference);
      } catch {}
    },
    resolve(): void {
      this.theme = this.preference === 'system' ? systemTheme() : this.preference;
      document.documentElement.dataset.theme = this.theme;
      applyThemeColor();
      this.watchSystem();
    },
    watchSystem(): void {
      if (this.preference !== 'system' || watching) return;
      const mq = globalThis.matchMedia?.('(prefers-color-scheme: light)');
      if (!mq?.addEventListener) return;
      watching = true;
      mq.addEventListener('change', () => this.resolve());
    },
    init(): void {
      let saved: string | null = null;
      try {
        saved = localStorage.getItem(THEME_KEY);
      } catch {}
      if (saved === 'light' || saved === 'dark' || saved === 'system') {
        this.apply(saved);
      } else {
        this.apply('system');
      }
    },
  },
});

let watching = false;
