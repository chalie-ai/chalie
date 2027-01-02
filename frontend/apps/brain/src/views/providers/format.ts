import type { Provider } from '../../api/providers';

export function eyeTitle(p: Provider): string {
  if (p.supports_vision && p.image_limit > 0) {
    return `Sees images (${p.image_limit} per request)`;
  }
  return p.supports_vision ? 'Sees images' : 'Can’t see images';
}

export function videoTitle(p: Provider): string {
  if (p.video_limit > 0) {
    return `Watches videos (${p.video_limit} per request)`;
  }
  return 'Can’t watch videos';
}

export function formatTokens(n: number): string {
  if (n > 0 && n % 1048576 === 0) return `${n / 1048576}M`;
  const k = n / 1024;
  if (Number.isInteger(k) && k > 0 && (k & (k - 1)) === 0) return `${k}K`;
  if (n >= 1000000) return `${Math.round(n / 1000000)}M`;
  if (n >= 1000) return `${Math.round(n / 1000)}K`;
  return String(n);
}