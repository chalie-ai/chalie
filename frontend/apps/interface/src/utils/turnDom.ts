import { createVNode, render } from 'vue';
import type { App, AppContext, Component } from 'vue';
import TurnView from '../components/conversation/TurnView.vue';
import type { ConversationTurnBlock, DelegateTurnBlock } from '../api/conversation';
import { clearLiveTurnsForToolCallsResolved } from './liveActTrail';
// Called only at run time, never at module load, so the import cycle with
// driftDispatcher is harmless.
import { isOpenPanelTurn } from './driftDispatcher';

let appContext: AppContext | null = null;

/**
 * Persist the created app's context so vnodes mounted outside the component
 * tree (e.g. by WS handlers) can resolve Pinia stores and provide/inject.
 */
export function registerAppContext(app: App): void {
  appContext = app._context;
}

/** Look up a turn element by its data-keyed identity, optionally scoped to
 *  one surface's container (multiple surfaces can render the same turn_id —
 *  e.g. the thread list AND the thread panel — so an unscoped lookup would be
 *  ambiguous). */
export function getTurnEl(
  turnId: number,
  type: string,
  container?: ParentNode,
): HTMLElement | null {
  const scope: ParentNode = container ?? document;
  return scope.querySelector<HTMLElement>(`[data-turn-id="${turnId}"][data-type="${type}"]`);
}

/** The type stamped on the first rendered copy of a turn, UNSCOPED by type —
 *  deliberately, since resolving the type is exactly the point (a turn_id is
 *  only unique per type, so scanning by type would require already knowing
 *  the answer). Used to recover a WS frame's identity when the frame itself
 *  omits `type` rather than guessing it. Null when no copy is rendered
 *  anywhere yet. A delegate turn's copy carries no type at all, so it can
 *  never answer for a same-id typed turn. */
export function findTurnType(turnId: number): string | null {
  return (
    document.querySelector<HTMLElement>(`[data-turn-id="${turnId}"][data-type]`)?.dataset.type ??
    null
  );
}

/** A delegate turn's element inside one surface's container. Delegate copies
 *  are stamped `data-channel` and never `data-type`, so no typed lookup can
 *  reach them, and this one cannot reach a typed copy. */
function getDelegateTurnEl(
  turnId: number,
  channel: string,
  container: ParentNode,
): HTMLElement | null {
  return container.querySelector<HTMLElement>(
    `[data-turn-id="${turnId}"][data-channel="${CSS.escape(channel)}"]`,
  );
}

/** Every rendered copy of a turn, across ALL surfaces — used by effects that
 *  must reach every visible copy of a turn (working/done flags, removal). */
function getAllTurnEls(turnId: number, type: string): HTMLElement[] {
  return Array.from(
    document.querySelectorAll<HTMLElement>(`[data-turn-id="${turnId}"][data-type="${type}"]`),
  );
}

// ── Live-working bookkeeping (mount-time race fix) ───────────────────────────
//
// A WS 'working' frame for a brand-new turn always arrives BEFORE its first
// fetch-driven upsertTurn/mount. setTurnWorking's early-return (preserved
// below for turnDom.spec.ts's asserted "silent no-op" behaviour when no
// element exists yet) would otherwise silently drop that signal, leaving a
// freshly-mounted turn with no data-working attribute until the NEXT signal
// arrives. `_liveWorking` records the signal regardless of whether an
// element exists yet; `upsertTurn` consults it at mount/patch time so a live
// 'true' always wins over a stale fetched snapshot's `false` (a fetch can
// only race BEHIND the WS frame that triggered it, never ahead of it — a
// `false` snapshot never legitimately overrides an already-recorded live
// 'true'). The reverse isn't specially protected: once a settle signal
// clears the set, a very late in-flight fetch resolving afterwards reads the
// already-settled `block.working` correctly regardless.
const _liveWorking = new Set<string>();

function workingKey(turnId: number, type: string): string {
  return `${type}:${turnId}`;
}

/** Snapshot of every `type:turnId` key currently recorded as live-working —
 *  includes turns whose 'working' frame arrived before any element rendered.
 *  Consumed by session's disconnect handler, which must remember what was in
 *  flight BEFORE clearing the visual state it would otherwise scan for on
 *  reconnect. */
export function liveWorkingKeys(): string[] {
  return Array.from(_liveWorking);
}

/** True if any scheduled turn is currently recorded as done (D16 "settled
 *  unseen") — used by the nav to surface unseen scheduled content as a
 *  visual cue. */
export function hasDoneScheduled(): boolean {
  for (const key of _liveDone) {
    if (key.startsWith('scheduled:')) return true;
  }
  return false;
}

/** True if the DOM contract currently considers this turn in flight — a live
 *  'working' signal recorded (even before any element existed) OR an actual
 *  rendered copy still carrying `data-working`. */
export function isTurnWorking(turnId: number, type: string): boolean {
  return (
    _liveWorking.has(workingKey(turnId, type)) ||
    getAllTurnEls(turnId, type).some((el) => el.hasAttribute('data-working'))
  );
}

/** True if any turn of this type has work in flight — a live 'working'
 *  signal or a rendered copy carrying `data-working`. */
export function isAnyTurnWorking(type: string): boolean {
  for (const key of _liveWorking) {
    if (key.startsWith(`${type}:`)) return true;
  }
  return document.querySelector(`[data-working][data-type="${type}"]`) != null;
}

/** The prefix of the thread list's surface ids, one per group — `thread-list:none`
 *  and `thread-list:<project id>` — ThreadGroup.vue registers them; a send echo
 *  never lands there (see `resolveScopeContainer`). */
export const THREAD_LIST_SURFACE_ID = 'thread-list';

/** `type:turnId` keys marked done (D16, "settled unseen") — the `done`
 *  counterpart to `_liveWorking`, and needed for the same reason: a settle
 *  frame routinely arrives for a turn NO surface renders (a scheduled turn
 *  finishing with the dock closed is the common case, not the edge), where
 *  `setTurnDone` would stamp zero elements and the state would be lost. The
 *  record is authoritative; the DOM attribute is its rendered projection. */
const _liveDone = new Set<string>();

/** True if this turn is marked done (D16) — live record first (covers turns
 *  with no rendered copy), then any rendered copy's `data-done` attribute. */
export function isTurnDone(turnId: number, type: string): boolean {
  return (
    _liveDone.has(workingKey(turnId, type)) ||
    getAllTurnEls(turnId, type).some((el) => el.hasAttribute('data-done'))
  );
}

/** The raw text of the LAST user row inside a given turn host — used by
 *  `session.requestStop` (D6) to restore an interrupted turn's draft without
 *  a stored record. Deliberately scoped to a CALLER-SUPPLIED host rather than
 *  looked up document-wide: the same turn_id can render two different row
 *  sets on different surfaces, so only the copy the stop actually
 *  originated from is unambiguous. */
export function lastUserText(turnHost: ParentNode): string {
  const rows = turnHost.querySelectorAll<HTMLElement>('[data-user-text]');
  const last = rows[rows.length - 1];
  return last?.dataset.userText ?? '';
}

// ── D14 — surface registry ───────────────────────────────────────────────────

/** The direction a surface places its turn hosts in its container —
 *  `'asc'` (the default): ascending turn_id, and an existing host never moves
 *  on a re-upsert, the order only deciding where a fresh host lands.
 *  `'activity'`: ascending by the block's version (its highest message id, the
 *  `data-version` stamp on the host), tie-broken by turn_id — and because the
 *  version IS the sort key, a re-upsert whose version rose re-slots its host
 *  instead of leaving it where it was. That is how the thread list keeps itself
 *  ordered by last activity: oldest-active at the top, the thread that just
 *  gained a message at the bottom, matching a backend that pages threads by
 *  their highest message id. */
export type SurfaceOrder = 'asc' | 'activity';

/**
 * A registered render target for a ConfigType — the thread list mounts
 * ThreadRow, the thread panel mounts TurnView. `accepts` filters which
 * turn_ids render here (default: every turn of this type). `order` selects
 * where a host is placed — and on an `'activity'` surface re-slots it when its
 * version rises (see `SurfaceOrder`; default 'asc', every surface but the
 * thread list). `keeps` reads the fetched block: when it
 * says no, the turn leaves this surface (the thread list drops a thread that
 * moved to the other side of the archive).
 *
 * A surface is addressed by EITHER a ConfigType or a delegate turn's full
 * channel, never both: typed fan-out skips channel surfaces and the delegate
 * upsert skips typed ones, so a delegate's turn_id — which collides with user
 * turn ids — can only ever render where its channel was registered.
 */
interface SurfaceBase {
  id: string;
  container: HTMLElement;
  component: Component;
  accepts?: (turnId: number) => boolean;
  keeps?: (block: ConversationTurnBlock) => boolean;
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

/** Take one turn off one surface, leaving its other surfaces as they are. */
function dropTurn(turnId: number, type: string, container: HTMLElement): void {
  const host = getTurnEl(turnId, type, container)?.parentElement;
  if (!host) return;
  render(null, host);
  host.remove();
  notifyUpserted({ turnId, type });
}

/** Unmount and remove every rendered turn host from a surface's container —
 *  used when a surface tears down (e.g. the thread panel closes). */
export function clearSurfaceContainer(container: HTMLElement): void {
  for (const host of Array.from(container.children)) {
    render(null, host as HTMLElement);
    host.remove();
  }
}

/** Resolve the surface container that will host a thread's UPCOMING turn —
 *  the surface currently accepting that turn_id (the open thread panel).
 *  Resolves by SCOPE rather than surface id, since its callers
 *  (`utils/sendEcho.ts`, `session.requestStop`) know only the scope. Null
 *  when nothing currently claims the scope — the caller no-ops. */
export function resolveScopeContainer(threadId: number, type: string): HTMLElement | null {
  for (const surface of _surfaces.values()) {
    if (surface.id.startsWith(THREAD_LIST_SURFACE_ID)) continue;
    if (surface.type !== type) continue;
    if (surface.accepts && !surface.accepts(threadId)) continue;
    return surface.container;
  }
  return null;
}

// ── D13 — version guard ──────────────────────────────────────────────────────

export interface UpsertOptions {
  /** Bypass the monotonic version guard. Two callers, both terminal: the
   *  post-cancel reconcile, whose server-stripped block can legitimately
   *  shrink (see driftDispatcher's cancelled-branch comment), and the
   *  completed/crashed settle, where the turn is immutable and the settled
   *  block must land (see driftDispatcher's terminal-branch comment). */
  force?: boolean;
  /** This read's place in request order: a `nextTicket()` taken BEFORE the
   *  read was sent. A block whose ticket is older than the last one applied to
   *  its turn is dropped whole, `force` or not. The version can't order two
   *  reads of a turn that gained no rows in between, so without this a slow
   *  early read repaints over a later one (a settle, a cancel reconcile).
   *  Omitted: the block is applied and nothing is recorded. */
  ticket?: number;
}

// The highest ticket applied per turn, keyed like `workingKey` (by type, or by
// channel for a delegate turn). A high-water mark rather than "only the newest
// read lands": when the newest read fails, an older one still applies. Never
// pruned: turn_ids are never reissued, and a removed turn's mark is what stops
// an older read from bringing it back.
let _lastTicket = 0;
const _appliedTickets = new Map<string, number>();

/** Take the ticket for a read about to be sent (see `UpsertOptions.ticket`). */
export function nextTicket(): number {
  return ++_lastTicket;
}

/** False when `ticket` is older than the last one applied under `key`;
 *  otherwise records it. An untracked read is always admitted. */
function admitTicket(key: string, ticket: number | undefined): boolean {
  if (ticket === undefined) return true;
  if (ticket < (_appliedTickets.get(key) ?? 0)) return false;
  _appliedTickets.set(key, ticket);
  return true;
}

function blockVersion(block: Pick<ConversationTurnBlock, 'messages'>): number {
  let v = 0;
  for (const m of block.messages) {
    const n = Number.parseInt(m.id, 10);
    if (n > v) v = n;
  }
  return v;
}

/** Insert or replace a turn block inside `container`, preserving the
 *  surface's order — ascending turn_id by default, or ascending by version on
 *  an `'activity'` surface, where a re-upsert whose version rose also moves
 *  the existing host to its new slot (the surface's own placement direction,
 *  passed through by the surface fan-out below). Guarded by a monotonic
 *  `data-version` stamp on the host element (the block's highest message id)
 *  unless `options.force` is set —
 *  an incoming block whose version is STRICTLY lower than what's already
 *  rendered is dropped; an equal version re-applies (idempotent self-heal). */
export function upsertTurn(
  block: ConversationTurnBlock,
  type: string,
  container: HTMLElement,
  component: Component = TurnView,
  options: UpsertOptions = {},
  order: SurfaceOrder = 'asc',
): HTMLElement | null {
  const host = placeHost(getTurnEl(block.turn_id, type, container), container, block, options, order);
  if (!host) return null;
  mount(host, component, { block, type });
  stampWorking(host, block, type);
  notifyUpserted({ turnId: block.turn_id, type, block });
  return host;
}

/** The host a block renders into, version-guarded (see `upsertTurn`): the
 *  existing copy's wrapper — re-slotted when the surface sorts by something
 *  the version feeds directly, i.e. `'activity'` — or a new one placed into
 *  `container` in the surface's order (`order`). Null when the block is
 *  strictly older than what is rendered. */
function placeHost(
  existing: HTMLElement | null,
  container: HTMLElement,
  block: Pick<ConversationTurnBlock, 'turn_id' | 'messages'>,
  options: UpsertOptions,
  order: SurfaceOrder = 'asc',
): HTMLElement | null {
  const version = blockVersion(block);
  if (existing) {
    const host = existing.parentElement!;
    const currentVersion = Number.parseInt(host.dataset.version ?? '-1', 10);
    if (!options.force && currentVersion > version) return null;
    host.dataset.version = String(version);
    // On an 'activity' surface the version IS the sort key, so a version that
    // moved (up, or down under `force`) invalidates the slot the host sits in.
    // Re-inserting it there is a no-op when the version is unchanged. An 'asc'
    // surface is keyed by turn_id alone, which never changes: its hosts never
    // move.
    if (order === 'activity') insertInOrder(container, host, block.turn_id, order);
    return host;
  }
  const host = document.createElement('div');
  host.dataset.version = String(version);
  insertInOrder(container, host, block.turn_id, order);
  return host;
}

/** Stamp `data-working` on a just-(re)mounted turn's own root element
 *  (found via `getTurnEl` scoped to `host` — the component's rendered root
 *  sits one level BELOW the wrapper `host` div, not on it). Combines the
 *  freshly-rendered block's own `working` flag with any live WS signal
 *  recorded before this element existed (see `_liveWorking` above) — the
 *  live signal wins over a stale snapshot's `false`. This is the mount-time
 *  fix for the gap where `setTurnWorking` no-ops on a not-yet-rendered turn.
 *  `data-done` (the unread dot) is stamped the same way, from the block's
 *  server flag plus the live settle record. */
function stampWorking(host: HTMLElement, block: ConversationTurnBlock, type: string): void {
  const el = getTurnEl(block.turn_id, type, host);
  if (!el) return;
  const key = workingKey(block.turn_id, type);
  const working = block.working || _liveWorking.has(key);
  if (working) {
    el.setAttribute('data-working', 'true');
  } else {
    el.removeAttribute('data-working');
  }
  // Unread when the server says so (covers a reload, or a read on another
  // device) or a settle landed while nothing rendered this turn — never for
  // the thread open in the panel. A server `false` clears it: read elsewhere.
  const unseen = block.unread === true && !isOpenPanelTurn(block.turn_id, type);
  if (_liveDone.has(key) || unseen) {
    el.setAttribute('data-done', 'true');
  } else if (block.unread === false) {
    el.removeAttribute('data-done');
  }
}

/** Registered by `utils/sendEcho.ts`, lazily on its first real
 *  use rather than at that module's own top level (this module's default
 *  surface component, TurnView, transitively imports stores/session.ts,
 *  which imports sendEcho.ts back — an eager top-level registration call
 *  would run mid-cycle, before this file's own `let` below has executed).
 *  Notified after every real-content upsert below so the transient send echo
 *  can clear the moment the content it was standing in for actually lands.
 *  Dependency injection rather than a static import: sendEcho.ts already
 *  imports this module's surface registry (`resolveScopeContainer` above) to
 *  resolve where to mount its echo, so a reverse import here would cycle —
 *  same rationale as driftDispatcher's `registerSessionHooks`/`hooks()`. */
type TurnLandedHook = (turnId: number, type: string) => void;
let _turnLandedHook: TurnLandedHook | null = null;
export function onTurnLanded(hook: TurnLandedHook): void {
  _turnLandedHook = hook;
}

/**
 * Fan a block out to EVERY registered surface of its type whose `accepts`
 * passes (default: all). The dispatcher fetches a block ONCE per signal and
 * reaches every surface (the thread list + an open thread panel, say) through this.
 */
export function upsertTurnToSurfaces(
  block: ConversationTurnBlock,
  type: string,
  options: UpsertOptions = {},
): void {
  // An out-of-order read is dropped before it touches anything, so it can't
  // clear live pills either.
  if (!admitTicket(workingKey(block.turn_id, type), options.ticket)) return;

  // §6.5 step 4 — the block's persisted tool_calls supersede its RESOLVED
  // live pills (an unresolved pill, a step still running, is left to finish
  // live). Fired here, the one shared upsert path every fetched block passes
  // through — the DOM-contract port of the retired buffer's `_writeTurn`
  // call, without which a mid-turn refetch renders the frozen pill AND its
  // persisted chip side by side until the turn settles.
  clearLiveTurnsForToolCallsResolved(
    type,
    block.turn_id,
    block.messages.some((m) => m.tool_calls?.length),
  );

  let applied = false;
  for (const surface of _surfaces.values()) {
    if (surface.type !== type) continue;
    if (surface.accepts && !surface.accepts(block.turn_id)) continue;
    if (surface.keeps && !surface.keeps(block)) {
      dropTurn(block.turn_id, type, surface.container);
      continue;
    }
    if (upsertTurn(block, type, surface.container, surface.component, options, surface.order)) {
      applied = true;
    }
  }

  // Only signal a landing that actually rendered. A version-rejected no-op
  // (every surface dropped a strictly-stale block) wrote nothing, so it must
  // not fire the land hook that clears a live send echo — that would blank the
  // echoed text for content the DOM never received.
  if (applied) _turnLandedHook?.(block.turn_id, type);
}

/** True if a surface is registered to render this exact delegate turn — the
 *  dispatcher fetches a delegate block only when one is. */
export function hasDelegateSurface(channel: string, turnId: number): boolean {
  for (const surface of _surfaces.values()) {
    if (surface.channel !== channel) continue;
    if (surface.accepts && !surface.accepts(turnId)) continue;
    return true;
  }
  return false;
}

/**
 * Render a delegate turn's block on every surface registered for its exact
 * channel whose `accepts` passes. A delegate turn has no type and no
 * send echo, so nothing here records working/done state or fires the land
 * hook; the block itself carries everything its render needs.
 */
export function upsertDelegateTurn(block: DelegateTurnBlock, options: UpsertOptions = {}): void {
  const { channel } = block;
  if (!admitTicket(workingKey(block.turn_id, channel), options.ticket)) return;
  clearLiveTurnsForToolCallsResolved(
    channel,
    block.turn_id,
    block.messages.some((m) => m.tool_calls?.length),
  );
  for (const surface of _surfaces.values()) {
    if (surface.channel !== channel) continue;
    if (surface.accepts && !surface.accepts(block.turn_id)) continue;
    const existing = getDelegateTurnEl(block.turn_id, channel, surface.container);
    const host = placeHost(existing, surface.container, block, options, surface.order);
    if (!host) continue;
    mount(host, surface.component, { block });
    notifyUpserted({ turnId: block.turn_id, channel, block });
  }
}

function mount(host: HTMLElement, component: Component, props: Record<string, unknown>): void {
  const vnode = createVNode(component, props);
  vnode.appContext = appContext;
  render(vnode, host);
}

/** Tell listeners a turn re-rendered. A typed turn is named by `type`, a
 *  delegate turn by its `channel`; either carries the block it rendered,
 *  except when the turn just LEFT a surface (`dropTurn`), which has none to
 *  hand on. A listener that reads `block` therefore takes either kind. */
function notifyUpserted(
  detail:
    | { turnId: number; type: string; block?: ConversationTurnBlock }
    | { turnId: number; channel: string; block?: DelegateTurnBlock },
): void {
  document.dispatchEvent(new CustomEvent('turn-upserted', { detail }));
}

/** Find the right slot in `container` so children stay sorted by the surface's
 *  key — ascending turn_id on an `'asc'` surface (the original behaviour,
 *  unchanged), or ascending by the host's `data-version` on an `'activity'`
 *  surface, where the turn_id breaks a tie. Also how an `'activity'` host
 *  MOVES: re-inserting an already-attached node relocates it, and its own entry
 *  in the scan never compares as strictly after itself, so a host whose version
 *  did not change stays exactly where it was. */
function insertInOrder(
  container: HTMLElement,
  host: HTMLElement,
  turnId: number,
  order: SurfaceOrder = 'asc',
): void {
  // The first host that belongs after the new one: a higher turn_id ascending,
  // or the first one whose (version, turn_id) sorts after it on an 'activity'
  // surface.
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

/** True when this child belongs AFTER a host with `turnId` on an `'asc'`
 *  surface — a strictly higher turn_id. A child with no turn_id has no key to
 *  compare and is skipped. */
function sortsAfterInTurnId(child: Element, turnId: number): boolean {
  const id = readTurnId(child);
  return id !== null && id > turnId;
}

/** True when this child belongs AFTER a host of `version`/`turnId` on an
 *  `'activity'` surface: higher version, or the same version with a higher
 *  turn_id. A child with no version stamp is skipped, exactly as an
 *  un-turn-id'd child is on an 'asc' surface. */
function sortsAfterInActivity(child: Element, version: number | null, turnId: number): boolean {
  if (version === null) return false;
  const childVersion = readVersion(child);
  if (childVersion === null) return false;
  if (childVersion !== version) return childVersion > version;
  const id = readTurnId(child);
  return id !== null && id > turnId;
}

/** Read the `data-version` stamp off a host wrapper (placed there by
 *  `placeHost`) — null when this child is not a turn host. */
function readVersion(el: Element): number | null {
  const attr = el.getAttribute('data-version');
  if (attr === null) return null;
  const num = Number(attr);
  return Number.isNaN(num) ? null : num;
}

/** Read `data-turn-id` from an element or its first descendant that carries it. */
function readTurnId(el: Element): number | null {
  const attr =
    el.getAttribute('data-turn-id') ??
    el.querySelector('[data-turn-id]')?.getAttribute('data-turn-id') ??
    null;
  if (attr === null) return null;
  const num = Number(attr);
  return Number.isNaN(num) ? null : num;
}

/** Remove a turn's rendered host from EVERY surface (no-op when absent). A
 *  ticketed removal is a read's result like an upsert (see
 *  `UpsertOptions.ticket`): dropped when older, recorded otherwise. */
export function removeTurn(turnId: number, type: string, ticket?: number): void {
  if (!admitTicket(workingKey(turnId, type), ticket)) return;
  for (const el of getAllTurnEls(turnId, type)) {
    const host = el.parentElement;
    if (host) {
      render(null, host);
      host.remove();
    }
  }
  // A removed turn cannot be "working" or "settled unseen": drop any live
  // record so `isTurnWorking`/`isTurnDone` (which check the records before
  // the DOM) don't keep answering true for a turn that no longer exists,
  // and tell consumers.
  _liveDone.delete(workingKey(turnId, type));
  if (_liveWorking.delete(workingKey(turnId, type))) {
    document.dispatchEvent(
      new CustomEvent('turn-state-changed', {
        detail: { turnId, type, working: false },
      }),
    );
  }
}

/** Toggle the `data-working` attribute on every rendered copy and broadcast
 *  the change. */
export function setTurnWorking(turnId: number, type: string, working: boolean): void {
  const key = workingKey(turnId, type);
  if (working) {
    _liveWorking.add(key);
  } else {
    _liveWorking.delete(key);
  }

  // Dispatch even when no element is rendered yet: `isTurnWorking` derives
  // from the `_liveWorking` record above, so consumers (PresenceBar) must be
  // told the answer changed regardless of whether a DOM copy exists.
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

/** D16 — record the done (seen/unseen) state, stamp `data-done` on every
 *  rendered copy, and broadcast the change. The `_liveDone` record is kept
 *  even with zero rendered copies (see its comment) so `isTurnDone` and a
 *  later mount both still see the state. */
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
