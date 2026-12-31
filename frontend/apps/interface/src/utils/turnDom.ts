import { createVNode, render } from 'vue';
import type { App, AppContext, Component } from 'vue';
import ThreadView from '../components/conversation/ThreadView.vue';
import type { ThreadBlock, DelegateThreadBlock } from '../api/conversation';
import { closeOpenPanel, isOpenPanelTurn } from './driftDispatcher';
import { threadBox, useDraftsStore } from '../stores/drafts';

let appContext: AppContext | null = null;

export function registerAppContext(app: App): void {
  appContext = app._context;
}

export function getTurnEl(
  turnId: number,
  type: string,
  container?: ParentNode,
): HTMLElement | null {
  const scope: ParentNode = container ?? document;
  return scope.querySelector<HTMLElement>(`[data-thread-id="${turnId}"][data-type="${type}"]`);
}

export function findTurnType(turnId: number): string | null {
  return (
    document.querySelector<HTMLElement>(`[data-thread-id="${turnId}"][data-type]`)?.dataset.type ??
    null
  );
}

function getDelegateTurnEl(
  turnId: number,
  channel: string,
  container: ParentNode,
): HTMLElement | null {
  return container.querySelector<HTMLElement>(
    `[data-thread-id="${turnId}"][data-channel="${CSS.escape(channel)}"]`,
  );
}

function getAllTurnEls(turnId: number, type: string): HTMLElement[] {
  return Array.from(
    document.querySelectorAll<HTMLElement>(`[data-thread-id="${turnId}"][data-type="${type}"]`),
  );
}

const _liveWorking = new Set<string>();

function workingKey(turnId: number, type: string): string {
  return `${type}:${turnId}`;
}

export function liveWorkingKeys(): string[] {
  return Array.from(_liveWorking);
}

export function hasDoneScheduled(): boolean {
  for (const key of _liveDone) {
    if (key.startsWith('scheduled:')) return true;
  }
  return false;
}

export function isTurnWorking(turnId: number, type: string): boolean {
  return (
    _liveWorking.has(workingKey(turnId, type)) ||
    getAllTurnEls(turnId, type).some((el) => el.hasAttribute('data-working'))
  );
}

export function isAnyTurnWorking(type: string): boolean {
  for (const key of _liveWorking) {
    if (key.startsWith(`${type}:`)) return true;
  }
  return document.querySelector(`[data-working][data-type="${type}"]`) != null;
}

export const THREAD_LIST_SURFACE_ID = 'thread-list';

const _liveDone = new Set<string>();

export function isTurnDone(turnId: number, type: string): boolean {
  return (
    _liveDone.has(workingKey(turnId, type)) ||
    getAllTurnEls(turnId, type).some((el) => el.hasAttribute('data-done'))
  );
}

export function lastUserText(turnHost: ParentNode): string {
  const rows = turnHost.querySelectorAll<HTMLElement>('[data-user-text]');
  const last = rows[rows.length - 1];
  return last?.dataset.userText ?? '';
}

export type SurfaceOrder = 'asc' | 'activity';

interface SurfaceBase {
  id: string;
  container: HTMLElement;
  component: Component;
  accepts?: (turnId: number) => boolean;
  keeps?: (block: ThreadBlock) => boolean;
  order?: SurfaceOrder;
}
export type Surface = SurfaceBase &
  ({ type: string; channel?: never } | { channel: string; type?: never });

const _surfaces = new Map<string, Surface>();

export function registerSurface(surface: Surface): void {
  _surfaces.set(surface.id, surface);
}

export function unregisterSurface(id: string): void {
  _surfaces.delete(id);
}

function dropTurn(turnId: number, type: string, container: HTMLElement): void {
  if (!unmountHost(getTurnEl(turnId, type, container)?.parentElement)) return;
  notifyUpserted({ turnId, type });
}

function unmountHost(host: HTMLElement | null | undefined): boolean {
  if (!host || !_mounted.has(host)) return false;
  render(null, host);
  host.remove();
  _mounted.delete(host);
  return true;
}

export function clearSurfaceContainer(container: HTMLElement): void {
  for (const host of Array.from(container.children)) {
    render(null, host as HTMLElement);
    host.remove();
  }
}

export function resolveScopeContainer(threadId: number, type: string): HTMLElement | null {
  for (const surface of _surfaces.values()) {
    if (surface.id.startsWith(THREAD_LIST_SURFACE_ID)) continue;
    if (surface.type !== type) continue;
    if (surface.accepts && !surface.accepts(threadId)) continue;
    return surface.container;
  }
  return null;
}

export interface UpsertOptions {
  force?: boolean;
  ticket?: number;
}

let _lastTicket = 0;
const _appliedTickets = new Map<string, number>();

export function nextTicket(): number {
  return ++_lastTicket;
}

function admitTicket(key: string, ticket: number | undefined): boolean {
  if (ticket === undefined) return true;
  if (ticket < (_appliedTickets.get(key) ?? 0)) return false;
  _appliedTickets.set(key, ticket);
  return true;
}

export function upsertTurn(
  block: ThreadBlock,
  type: string,
  container: HTMLElement,
  component: Component = ThreadView,
  options: UpsertOptions = {},
  order: SurfaceOrder = 'asc',
): HTMLElement | null {
  const host = placeHost(getTurnEl(block.thread_id, type, container), container, block, options, order);
  if (!host) return null;
  const merged = withLoadedHistory(host, block);
  mount(host, component, { block: merged, type });
  stampWorking(host, merged, type);
  notifyUpserted({ turnId: block.thread_id, type, block: merged });
  return host;
}

function placeHost(
  existing: HTMLElement | null,
  container: HTMLElement,
  block: Pick<ThreadBlock, 'thread_id' | 'last_row_id'>,
  options: UpsertOptions,
  order: SurfaceOrder = 'asc',
): HTMLElement | null {
  const version = block.last_row_id;
  if (existing) {
    const host = existing.parentElement!;
    const currentVersion = Number.parseInt(host.dataset.version ?? '-1', 10);
    if (!options.force && currentVersion > version) return null;
    host.dataset.version = String(version);
    if (order === 'activity') insertInOrder(container, host, block.thread_id, order);
    return host;
  }
  const host = document.createElement('div');
  host.dataset.version = String(version);
  insertInOrder(container, host, block.thread_id, order);
  return host;
}

function stampWorking(host: HTMLElement, block: ThreadBlock, type: string): void {
  const el = getTurnEl(block.thread_id, type, host);
  if (!el) return;
  const key = workingKey(block.thread_id, type);
  const working = block.working || _liveWorking.has(key);
  if (working) {
    el.setAttribute('data-working', 'true');
  } else {
    el.removeAttribute('data-working');
  }
  const unseen = block.unread === true && !isOpenPanelTurn(block.thread_id, type);
  if (_liveDone.has(key) || unseen) {
    el.setAttribute('data-done', 'true');
  } else if (block.unread === false) {
    el.removeAttribute('data-done');
  }
}

type TurnLandedHook = (turnId: number, type: string) => void;
let _turnLandedHook: TurnLandedHook | null = null;
export function onTurnLanded(hook: TurnLandedHook): void {
  _turnLandedHook = hook;
}

export function upsertTurnToSurfaces(
  block: ThreadBlock,
  type: string,
  options: UpsertOptions = {},
): void {
  if (!admitTicket(workingKey(block.thread_id, type), options.ticket)) return;

  let applied = false;
  for (const surface of _surfaces.values()) {
    if (surface.type !== type) continue;
    if (surface.accepts && !surface.accepts(block.thread_id)) continue;
    if (surface.keeps && !surface.keeps(block)) {
      dropTurn(block.thread_id, type, surface.container);
      continue;
    }
    if (upsertTurn(block, type, surface.container, surface.component, options, surface.order)) {
      applied = true;
    }
  }

  if (applied) _turnLandedHook?.(block.thread_id, type);
}

export function hasDelegateSurface(channel: string, turnId: number): boolean {
  for (const surface of _surfaces.values()) {
    if (surface.channel !== channel) continue;
    if (surface.accepts && !surface.accepts(turnId)) continue;
    return true;
  }
  return false;
}

export function upsertDelegateTurn(block: DelegateThreadBlock, options: UpsertOptions = {}): void {
  const { channel } = block;
  if (!admitTicket(workingKey(block.thread_id, channel), options.ticket)) return;
  for (const surface of _surfaces.values()) {
    if (surface.channel !== channel) continue;
    if (surface.accepts && !surface.accepts(block.thread_id)) continue;
    const existing = getDelegateTurnEl(block.thread_id, channel, surface.container);
    const host = placeHost(existing, surface.container, block, options, surface.order);
    if (!host) continue;
    const merged = withLoadedHistory(host, block);
    mount(host, surface.component, { block: merged });
    notifyUpserted({ turnId: block.thread_id, channel, block: merged });
  }
}

type AnyThreadBlock = ThreadBlock | DelegateThreadBlock;

interface Mounted {
  component: Component;
  props: Record<string, unknown> & { block: AnyThreadBlock };
}

const _mounted = new WeakMap<HTMLElement, Mounted>();

function withLoadedHistory<B extends AnyThreadBlock>(host: HTMLElement, block: B): B {
  const previous = _mounted.get(host)?.props.block;
  if (!previous || !block.has_more || !block.turns.length) return block;
  const floor = block.turns[0];
  const older = previous.turns.filter((id) => id < floor);
  if (!older.length || older.length === previous.turns.length) return block;
  return { ...block, turns: [...older, ...block.turns], has_more: previous.has_more };
}

export function mountedBlock(container: HTMLElement): AnyThreadBlock | null {
  for (const host of Array.from(container.children)) {
    const mounted = host instanceof HTMLElement ? _mounted.get(host) : undefined;
    if (mounted) return mounted.props.block;
  }
  return null;
}

export function prependOlderTurns<B extends AnyThreadBlock>(page: B, container: HTMLElement): B | null {
  const el =
    page.type === null
      ? getDelegateTurnEl(page.thread_id, page.channel, container)
      : getTurnEl(page.thread_id, page.type, container);
  const host = el?.parentElement;
  const current = host ? _mounted.get(host) : undefined;
  if (!host || !current) return null;
  const loaded = current.props.block as B;
  const ceiling = loaded.turns[0] ?? Number.POSITIVE_INFINITY;
  const older = page.turns.filter((id) => id < ceiling);
  const merged = { ...loaded, turns: [...older, ...loaded.turns], has_more: page.has_more };
  mount(host, current.component, { ...current.props, block: merged });
  if (merged.type !== null) stampWorking(host, merged, merged.type);
  return merged;
}

function mount(host: HTMLElement, component: Component, props: Mounted['props']): void {
  const vnode = createVNode(component, props);
  vnode.appContext = appContext;
  render(vnode, host);
  _mounted.set(host, { component, props });
}

function notifyUpserted(
  detail:
    | { turnId: number; type: string; block?: ThreadBlock }
    | { turnId: number; channel: string; block?: DelegateThreadBlock },
): void {
  document.dispatchEvent(new CustomEvent('turn-upserted', { detail }));
}

function insertInOrder(
  container: HTMLElement,
  host: HTMLElement,
  turnId: number,
  order: SurfaceOrder = 'asc',
): void {
  const children = Array.from(container.children);
  const idx = children.findIndex((child) =>
    order === 'activity'
      ? sortsAfterInActivity(child, readVersion(host), turnId)
      : sortsAfterInTurnId(child, turnId),
  );
  if (idx === -1) {
    container.appendChild(host);
  } else {
    container.insertBefore(host, children[idx]);
  }
}

function sortsAfterInTurnId(child: Element, turnId: number): boolean {
  const id = readTurnId(child);
  return id !== null && id > turnId;
}

function sortsAfterInActivity(child: Element, version: number | null, turnId: number): boolean {
  if (version === null) return false;
  const childVersion = readVersion(child);
  if (childVersion === null) return false;
  if (childVersion !== version) return childVersion > version;
  const id = readTurnId(child);
  return id !== null && id > turnId;
}

function readVersion(el: Element): number | null {
  const attr = el.getAttribute('data-version');
  if (attr === null) return null;
  const num = Number(attr);
  return Number.isNaN(num) ? null : num;
}

function readTurnId(el: Element): number | null {
  const attr =
    el.getAttribute('data-thread-id') ??
    el.querySelector('[data-thread-id]')?.getAttribute('data-thread-id') ??
    null;
  if (attr === null) return null;
  const num = Number(attr);
  return Number.isNaN(num) ? null : num;
}

export function removeTurn(turnId: number, type: string, ticket?: number): void {
  if (!admitTicket(workingKey(turnId, type), ticket)) return;
  for (const el of getAllTurnEls(turnId, type)) {
    unmountHost(el.parentElement);
  }
  useDraftsStore().drop(threadBox(turnId, type));
  closeOpenPanel(turnId, type);
  notifyUpserted({ turnId, type });
  _liveDone.delete(workingKey(turnId, type));
  if (_liveWorking.delete(workingKey(turnId, type))) {
    document.dispatchEvent(
      new CustomEvent('turn-state-changed', {
        detail: { turnId, type, working: false },
      }),
    );
  }
}

export function setTurnWorking(turnId: number, type: string, working: boolean): void {
  const key = workingKey(turnId, type);
  if (working) {
    _liveWorking.add(key);
  } else {
    _liveWorking.delete(key);
  }

  for (const el of getAllTurnEls(turnId, type)) {
    if (working) {
      el.setAttribute('data-working', 'true');
    } else {
      el.removeAttribute('data-working');
    }
  }
  document.dispatchEvent(
    new CustomEvent('turn-state-changed', {
      detail: { turnId, type, working },
    }),
  );
}

export function setTurnDone(turnId: number, type: string, done: boolean): void {
  const key = workingKey(turnId, type);
  if (done) {
    _liveDone.add(key);
  } else {
    _liveDone.delete(key);
  }

  const els = getAllTurnEls(turnId, type);
  for (const el of els) {
    if (done) {
      el.setAttribute('data-done', 'true');
    } else {
      el.removeAttribute('data-done');
    }
  }
  document.dispatchEvent(
    new CustomEvent('turn-state-changed', {
      detail: { turnId, type, done },
    }),
  );
}
