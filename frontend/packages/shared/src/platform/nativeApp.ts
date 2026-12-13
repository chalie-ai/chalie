export type NativePlatform = 'macos' | 'ios';

export type NativeFeature = 'dictation' | 'location';

export interface NativeApp {
  platform: NativePlatform;
  changeServerUrl: string;
  features?: readonly string[];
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

export function hasNativeFeature(feature: NativeFeature): boolean {
  const features = nativeApp()?.features;
  return Array.isArray(features) && features.includes(feature);
}
