import { ConfigType } from '@chalie/shared';

export function readDomContext(el: HTMLElement | null): {
  turnId: number | null;
  type: string;
  channel: string | null;
  transcriptRowId: number | null;
  dockScope: number | null;
} {
  if (!el) {
    return { turnId: null, type: ConfigType.USER, channel: null, transcriptRowId: null, dockScope: null };
  }

  const turnIdEl = el.closest('[data-thread-id]');
  const typeEl = el.closest('[data-type]');
  const channelEl = el.closest('[data-channel]');
  const transcriptRowEl = el.closest('[data-transcript-row-id]');
  const dockScopeEl = el.closest('[data-dock-scope]');

  const parseTurnId = (attr: string | null): number | null => {
    if (!attr) return null;
    const num = Number(attr);
    return Number.isNaN(num) ? null : num;
  };

  const turnId = parseTurnId(turnIdEl?.getAttribute('data-thread-id') ?? null);
  const type = typeEl?.getAttribute('data-type') ?? ConfigType.USER;
  const channel = channelEl?.getAttribute('data-channel') ?? null;
  const transcriptRowId = parseTurnId(transcriptRowEl?.getAttribute('data-transcript-row-id') ?? null);
  const dockScope = parseTurnId(dockScopeEl?.getAttribute('data-dock-scope') ?? null);

  return { turnId, type, channel, transcriptRowId, dockScope };
}
