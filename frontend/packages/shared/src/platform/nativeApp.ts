export type NativePlatform = 'macos' | 'ios';

export interface NativeApp {
  platform: NativePlatform;
  changeServerUrl: string;
}

declare global {
  interface Window {
    chalieApp?: NativeApp;
  }
}

export function nativeApp(): NativeApp | null {
  const app = window.chalieApp;
  return app && typeof app.changeServerUrl === 'string' ? app : null;
}
