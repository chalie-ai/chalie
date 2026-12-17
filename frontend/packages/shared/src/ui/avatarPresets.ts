export type AvatarHair = 'short' | 'curly' | 'long' | 'bun' | 'beanie' | 'none';
export type AvatarKind = 'cat' | 'bear' | 'robot';
export type AvatarExtra = 'glasses' | 'beard';

export interface AvatarPreset {
  bg: string;
  skin?: string;
  hair?: AvatarHair;
  hc?: string;
  shirt?: string;
  x?: AvatarExtra;
  kind?: AvatarKind;
}

export const AVATAR_PRESETS: readonly AvatarPreset[] = [
  { bg: '#FF4FA3', skin: '#F2C9A0', hair: 'short', hc: '#3B2A20', shirt: '#0E0B10' },
  { bg: '#7B5CFF', skin: '#8D5A3B', hair: 'curly', hc: '#1E1414', shirt: '#FFD23F' },
  { bg: '#5CF2B8', skin: '#F6D3B3', hair: 'long', hc: '#E0A84A', shirt: '#7B5CFF' },
  { bg: '#FFD23F', skin: '#C68B5E', hair: 'bun', hc: '#2A1C14', shirt: '#FF4FA3' },
  { bg: '#6EC1FF', skin: '#E8B48C', hair: 'beanie', hc: '#FF6B5E', shirt: '#0E0B10' },
  { bg: '#FF6B5E', skin: '#F3CFB0', hair: 'short', hc: '#C9C2CE', shirt: '#5CF2B8', x: 'glasses' },
  { bg: '#2E2634', skin: '#A86E48', hair: 'short', hc: '#1E1414', shirt: '#FF4FA3', x: 'beard' },
  { bg: '#E3DAE8', skin: '#F6D3B3', hair: 'long', hc: '#7A3B1E', shirt: '#6EC1FF', x: 'glasses' },
  { bg: '#7B5CFF', skin: '#5C3A26', hair: 'none', hc: '#000', shirt: '#5CF2B8', x: 'glasses' },
  { bg: '#5CF2B8', kind: 'cat' },
  { bg: '#FFD23F', kind: 'bear' },
  { bg: '#FF4FA3', kind: 'robot' },
];

const K = '#0E0B10';

const CURL_CIRCLES: readonly (readonly [number, number, number])[] = [
  [22, 24, 5],
  [24.5, 18, 5.5],
  [30, 15, 6],
  [37, 16, 5.5],
  [42, 21, 5],
  [43.5, 26, 3.5],
  [20.5, 28, 3.5],
];

export function avatarSvg(index: number): string {
  const a = AVATAR_PRESETS[index];
  let s = `<rect width="64" height="64" fill="${a.bg}"/>`;
  if (a.kind === 'cat') {
    s += `<path d="M14 64c0-11 8-17 18-17s18 6 18 17z" fill="#6F6877"/><path d="M19 25 20 9l10 9zM45 25 44 9 34 18z" fill="#8A8390"/><path d="M21.5 20.5 22 13l5 4.5zM42.5 20.5 42 13l-5 4.5z" fill="#F7B6D2"/><circle cx="32" cy="32" r="14" fill="#8A8390"/><circle cx="26.5" cy="31" r="2" fill="${K}"/><circle cx="37.5" cy="31" r="2" fill="${K}"/><path d="M30.4 35.5h3.2L32 37.4z" fill="#FF4FA3"/><path d="M27 38.5c2 2 3.5 2 5 .5 1.5 1.5 3 1.5 5-.5" stroke="${K}" stroke-width="1.4" fill="none" stroke-linecap="round"/><path d="M17 34h6M17 37.5l6-1.5M47 34h-6M47 37.5l-6-1.5" stroke="#F5F0F7" stroke-width="1" stroke-linecap="round"/>`;
  } else if (a.kind === 'bear') {
    s += `<path d="M14 64c0-11 8-17 18-17s18 6 18 17z" fill="#7A5232"/><circle cx="20.5" cy="20" r="6" fill="#9A6A43"/><circle cx="43.5" cy="20" r="6" fill="#9A6A43"/><circle cx="20.5" cy="20" r="3" fill="#D9B48F"/><circle cx="43.5" cy="20" r="3" fill="#D9B48F"/><circle cx="32" cy="32" r="14" fill="#9A6A43"/><ellipse cx="32" cy="38" rx="7.5" ry="5.5" fill="#D9B48F"/><ellipse cx="32" cy="36" rx="2.6" ry="1.9" fill="${K}"/><circle cx="26.5" cy="30" r="1.9" fill="${K}"/><circle cx="37.5" cy="30" r="1.9" fill="${K}"/><path d="M30 40q2 1.6 4 0" stroke="${K}" stroke-width="1.3" fill="none" stroke-linecap="round"/>`;
  } else if (a.kind === 'robot') {
    s += `<path d="M14 64c0-11 8-17 18-17s18 6 18 17z" fill="${K}"/><path d="M32 16V9" stroke="${K}" stroke-width="2"/><circle cx="32" cy="8" r="3" fill="#FFD23F"/><rect x="15" y="25" width="4" height="9" rx="2" fill="#5B5363"/><rect x="45" y="25" width="4" height="9" rx="2" fill="#5B5363"/><rect x="18" y="16" width="28" height="27" rx="8" fill="#F5F0F7"/><circle cx="26" cy="28" r="3.2" fill="${K}"/><circle cx="38" cy="28" r="3.2" fill="${K}"/><circle cx="27" cy="27" r="1" fill="#F5F0F7"/><circle cx="39" cy="27" r="1" fill="#F5F0F7"/><rect x="26" y="35" width="12" height="3" rx="1.5" fill="#7B5CFF"/>`;
  } else {
    const skin = a.skin ?? '';
    const hair = a.hair ?? 'none';
    const hc = a.hc ?? '';
    const shirt = a.shirt ?? '';
    if (hair === 'long') s += `<path d="M19 30c0-11 6-18 13-18s13 7 13 18v17H19z" fill="${hc}"/>`;
    s += `<path d="M12 64c0-11 9-18 20-18s20 7 20 18z" fill="${shirt}"/><rect x="28" y="37" width="8" height="11" rx="3" fill="${skin}"/><circle cx="32" cy="29" r="12" fill="${skin}"/><circle cx="27.5" cy="30" r="1.7" fill="${K}"/><circle cx="36.5" cy="30" r="1.7" fill="${K}"/>`;
    if (a.x === 'beard') s += `<path d="M20.5 30c.5 8 5 12.5 11.5 12.5S43 38 43.5 30c-2 3.5-5.5 5-11.5 5s-9.5-1.5-11.5-5z" fill="${hc}"/>`;
    else s += `<path d="M28.5 35q3.5 2.6 7 0" stroke="${K}" stroke-width="1.6" fill="none" stroke-linecap="round"/>`;
    if (hair === 'short' || hair === 'bun') s += `<path d="M20 28c-.5-9 5-15 12-15s12.5 6 12 15c-2-5-6-7.5-12-7.5S22 23 20 28z" fill="${hc}"/>`;
    if (hair === 'bun') s += `<circle cx="32" cy="11.5" r="5" fill="${hc}"/>`;
    if (hair === 'long') s += `<path d="M20 28c0-9 5.5-14.5 12-14.5S44 19 44 28c-3-4-6-6-9-6.5-1 2-5 4-15 6.5z" fill="${hc}"/>`;
    if (hair === 'curly') s += CURL_CIRCLES.map(([x, y, r]) => `<circle cx="${x}" cy="${y}" r="${r}" fill="${hc}"/>`).join('');
    if (hair === 'beanie') s += `<path d="M19.5 27c0-9 5.5-14 12.5-14s12.5 5 12.5 14z" fill="${hc}"/><rect x="19" y="23.5" width="26" height="5" rx="2.5" fill="${hc}"/><rect x="19" y="23.5" width="26" height="5" rx="2.5" fill="${K}" opacity=".18"/><circle cx="32" cy="11.5" r="3.2" fill="#F5F0F7"/>`;
    if (a.x === 'glasses') s += `<g stroke="${K}" stroke-width="1.4" fill="none"><circle cx="27.5" cy="30" r="3.7"/><circle cx="36.5" cy="30" r="3.7"/><path d="M31.2 30h1.6"/></g>`;
  }
  return `<svg viewBox="0 0 64 64" aria-hidden="true">${s}</svg>`;
}