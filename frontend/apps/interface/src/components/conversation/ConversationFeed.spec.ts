// @vitest-environment happy-dom
/**
 * The thread list — feature spec.
 *
 * Opening the chat lists the 10 most recent threads, newest at the BOTTOM and
 * the page scrolled to the bottom, one row each; reaching the top lists the
 * next 10 older ones above them, until none are left. A thread stays on the
 * list until it is archived: a new thread is added at the bottom and rows
 * refresh, but only archiving takes one off. With
 * no threads at all, the list says how to start one. Its tabs list the active
 * threads or the archived ones, never both; archiving offers Undo, and an
 * archived thread offers Restore.
 *
 * Real throughout: ConversationFeed, the ThreadRow and archive control it
 * renders, the turnDom surface registry, the real Pinia stores, the toast, and
 * the real REST wrappers and shared ApiClient. Two things are stood in for.
 * `fetch` is the network boundary, answered with `total` threads, of which
 * `archivedIds` are archived. The page's geometry is
 * modelled, because happy-dom has no layout: each rendered row is `rowPx`
 * tall and the viewport 800px. A scroll moves the page and fires `scroll` only
 * when the position changes.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import type { VueWrapper } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { ConfigType } from '@chalie/shared';
import ConversationFeed from './ConversationFeed.vue';
import type { ConversationTurnBlock } from '../../api/conversation';
import { upsertTurnToSurfaces } from '../../utils/turnDom';
import { useSessionStore } from '../../stores/session';

const VIEWPORT = 800;
/** Height above the first row (the list's heading). */
const HEAD_PX = 100;

/** One page of `GET /api/threads/all` the feed sent, and which tab it was
 *  for: `'0'` the active threads, `'1'` the archived ones. */
interface ListRead {
  limit: number;
  page: number;
  archived: string | null;
}

const active = (page: number): ListRead => ({ limit: 10, page, archived: '0' });
const archivedTab = (page: number): ListRead => ({ limit: 10, page, archived: '1' });

let total = 0;
let archivedIds = new Set<number>();
let workingIds = new Set<number>();
let rowPx = 400;
let scrollY = 0;
let lists: ListRead[] = [];
let batches: number[][] = [];
/** Archive changes the backend took, in order. */
let archives: { turnId: number; archived: boolean }[] = [];
/** While set, a page of the Archived tab waits on it before it answers. */
let holdArchived: Promise<void> | null = null;

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
}

function block(turnId: number): ConversationTurnBlock {
  const at = '2026-11-01T10:00:00Z';
  return {
    turn_id: turnId, gist: null, preview: `Question ${turnId}`, last_activity_at: at,
    working: workingIds.has(turnId), duration_ms: 1000, type: 'user', archived: archivedIds.has(turnId),
    messages: [
      { id: `${turnId}0`, role: 'user', content: `Question ${turnId}`, timestamp: at, created_at: at, turn_id: turnId },
      { id: `${turnId}1`, role: 'assistant', content: `Answer ${turnId}`, timestamp: at, created_at: at, turn_id: turnId },
    ],
  };
}

/** The backend, at the network boundary: `total` threads, newest first,
 *  listed a page at a time — the active ones, the archived ones, or both —
 *  read in batches or one at a time, and archived or restored one at a time. */
async function fakeBackend(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
  const url = new URL(String(input), 'http://chalie.test');
  if (url.pathname === '/api/threads/all') {
    const limit = Number(url.searchParams.get('limit'));
    const page = Number(url.searchParams.get('page'));
    const archived = url.searchParams.get('archived');
    // The Archived tab's count reads one row for its total; only pages of
    // rows are tallied.
    if (limit !== 1) lists.push({ limit, page, archived });
    if (archived === '1' && limit !== 1 && holdArchived) await holdArchived;
    const all = Array.from({ length: total }, (_, i) => total - i);
    const matching = archived === null ? all : all.filter((id) => archivedIds.has(id) === (archived === '1'));
    return json({
      success: true,
      result: matching.slice((page - 1) * limit, page * limit)
        .map((turn_id) => ({ turn_id, last_activity_at: null, row_count: 2, preview: '', gist: null, type: 'user' })),
      pagination: { page, limit, total: matching.length },
    });
  }
  if (url.pathname === '/api/threads/batch') {
    const ids = url.searchParams.getAll('id[]').map(Number);
    batches.push(ids);
    return json({ success: true, result: { blocks: ids.map(block) } });
  }
  const archive = /^\/api\/threads\/archive\/(\d+)$/.exec(url.pathname);
  if (archive && init?.method === 'POST') {
    const turnId = Number(archive[1]);
    const { archived } = JSON.parse(String(init.body)) as { archived: boolean };
    archives.push({ turnId, archived });
    if (archived) archivedIds.add(turnId);
    else archivedIds.delete(turnId);
    return json({ success: true, result: { turn_id: turnId, archived } });
  }
  const one = /^\/api\/threads\/(\d+)$/.exec(url.pathname);
  if (one) return json({ success: true, result: block(Number(one[1])) });
  return json({ error: 'unrouted' }, 404);
}

/** Thread ids on the list, top to bottom. */
function renderedRows(): number[] {
  return Array.from(document.querySelectorAll('.conversation-spine__turns > [data-version] [data-turn-id]'))
    .map((el) => Number(el.getAttribute('data-turn-id')));
}

function pageHeight(): number {
  return HEAD_PX + document.querySelectorAll('.conversation-spine__turns > [data-version]').length * rowPx;
}

function maxScroll(): number {
  return Math.max(0, pageHeight() - VIEWPORT);
}

function moveTo(y: number): void {
  const next = Math.min(Math.max(0, Math.round(y)), maxScroll());
  if (next === scrollY) return;
  scrollY = next;
  window.dispatchEvent(new Event('scroll'));
}

/** The reader scrolls to the very top, then waits for what that loads. */
async function readerReachesTop(): Promise<void> {
  moveTo(0);
  await flushPromises();
}

let wrapper: VueWrapper | null = null;

async function openChat(): Promise<VueWrapper> {
  wrapper = mount(ConversationFeed, { attachTo: document.body });
  await flushPromises();
  return wrapper;
}

const EMPTY_NOTE = 'No threads yet. Say something below to start one.';

beforeEach(() => {
  setActivePinia(createPinia());
  total = 0;
  archivedIds = new Set();
  workingIds = new Set();
  rowPx = 400;
  scrollY = 0;
  lists = [];
  batches = [];
  archives = [];
  holdArchived = null;
  vi.stubGlobal('fetch', fakeBackend);
  vi.stubGlobal('innerHeight', VIEWPORT);
  vi.spyOn(window, 'scrollY', 'get').mockImplementation(() => scrollY);
  vi.spyOn(document.documentElement, 'scrollHeight', 'get').mockImplementation(pageHeight);
  // The component scrolls the window with either `scrollTo` form; both are
  // routed through the modelled moveTo, which clamps and fires `scroll`.
  vi.spyOn(window, 'scrollTo').mockImplementation(
    ((a?: ScrollToOptions | number, b?: number) =>
      moveTo(typeof a === 'object' ? (a.top ?? 0) : (b ?? 0))) as typeof window.scrollTo,
  );
});

afterEach(() => {
  wrapper?.unmount();
  wrapper = null;
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  document.body.innerHTML = '';
});

describe('opening the chat', () => {
  it('lists only the 10 most recent threads, newest at the bottom, scrolled to the bottom', async () => {
    total = 60;

    const list = await openChat();

    expect(lists).toEqual([active(1)]);
    expect(batches).toEqual([[60, 59, 58, 57, 56, 55, 54, 53, 52, 51]]);
    expect(renderedRows()).toEqual([51, 52, 53, 54, 55, 56, 57, 58, 59, 60]);
    expect(list.text()).toContain('Question 60');
    expect(scrollY).toBe(maxScroll());
    expect(list.text()).not.toContain(EMPTY_NOTE);
  });

  it('asks for nothing more when every thread fits in one page', async () => {
    total = 8;

    await openChat();

    expect(lists).toEqual([active(1)]);
    expect(renderedRows()).toEqual([1, 2, 3, 4, 5, 6, 7, 8]);
  });

  it('keeps listing older pages while short rows leave the top in view, since such a page cannot be scrolled', async () => {
    // Rows of 30px: 10 of them (100 + 300 = 400px) sit under the 800px viewport,
    // so the page is unscrollable and its top counts as in view; the second page
    // (700px) too. The third (1000px) makes it scrollable, and restoring the
    // reader's place puts it at 200px — past the 150px that counts as the top.
    total = 60;
    rowPx = 30;

    await openChat();

    expect(lists).toEqual([1, 2, 3].map(active));
    expect(renderedRows()).toHaveLength(30);
  });

  it('says how to start a thread when there are none, and stops saying it once one arrives', async () => {
    total = 0;

    const list = await openChat();

    expect(renderedRows()).toEqual([]);
    expect(list.text()).toContain(EMPTY_NOTE);

    upsertTurnToSurfaces(block(1), ConfigType.USER);
    await flushPromises();

    expect(renderedRows()).toEqual([1]);
    expect(list.text()).not.toContain(EMPTY_NOTE);
  });
});

describe('reaching the top', () => {
  it('lists exactly the next 10 older threads above each time, until none are left, keeping the reader in place', async () => {
    total = 25;
    await openChat();

    await readerReachesTop();

    expect(lists).toEqual([active(1), active(2)]);
    expect(batches[1]).toEqual([15, 14, 13, 12, 11, 10, 9, 8, 7, 6]);
    expect(renderedRows()).toEqual(Array.from({ length: 20 }, (_, i) => i + 6));
    // The 10 rows that appeared above pushed the reader down past them.
    expect(scrollY).toBe(10 * rowPx);

    await readerReachesTop();

    expect(lists.at(-1)).toEqual(active(3));
    expect(renderedRows()).toEqual(Array.from({ length: 25 }, (_, i) => i + 1));
    expect(scrollY).toBe(5 * rowPx);

    await readerReachesTop();

    expect(lists).toHaveLength(3);
  });

  it('does not list anything while the reader is away from the top', async () => {
    total = 60;
    await openChat();

    // Anywhere but the top's 150px: the middle, and just short of the bottom.
    moveTo(1000);
    await flushPromises();
    moveTo(maxScroll() - 100);
    await flushPromises();

    expect(lists).toHaveLength(1);
  });

  it('puts a new thread at the bottom, keeps every thread it has listed, and keeps a reader at the bottom there', async () => {
    total = 30;
    await openChat();
    while (lists.length < 3) await readerReachesTop();
    expect(renderedRows()).toHaveLength(30);

    moveTo(maxScroll());
    await flushPromises();

    upsertTurnToSurfaces(block(31), ConfigType.USER);
    await flushPromises();

    expect(renderedRows()).toEqual(Array.from({ length: 31 }, (_, i) => i + 1));
    expect(scrollY).toBe(maxScroll());
  });

  it('moves a thread that gains a message to the bottom', async () => {
    // Threads 3..12 are listed; thread 4 is given the newest row of the lot.
    total = 12;
    await openChat();
    expect(renderedRows()).toEqual(Array.from({ length: 10 }, (_, i) => i + 3));

    const gained: ConversationTurnBlock = {
      ...block(4),
      messages: [...block(4).messages, { ...block(4).messages[1], id: '9999', content: 'And one more thing' }],
    };
    upsertTurnToSurfaces(gained, ConfigType.USER);
    await flushPromises();

    // It is now the most recently active, so it sits last; the rest stay put.
    expect(renderedRows()).toEqual([3, 5, 6, 7, 8, 9, 10, 11, 12, 4]);
  });
});

/** The list's tab whose label starts with `name`. */
function tab(name: 'Active' | 'Archived'): HTMLButtonElement {
  const found = Array.from(document.querySelectorAll<HTMLButtonElement>('.thread-list__tabs button'))
    .find((b) => (b.textContent ?? '').trim().startsWith(name));
  if (!found) throw new Error(`no ${name} tab`);
  return found;
}

const tabLabel = (name: 'Active' | 'Archived'): string => (tab(name).textContent ?? '').trim();

/** The archive control on a thread's row. */
function rowButton(turnId: number): HTMLButtonElement {
  const found = document.querySelector<HTMLButtonElement>(`[data-turn-id="${turnId}"] .archive-btn`);
  if (!found) throw new Error(`no archive control on row ${turnId}`);
  return found;
}

const toastText = (): string | null => document.querySelector('.chalie-toast span')?.textContent ?? null;
const undoButton = (): HTMLButtonElement | null => document.querySelector<HTMLButtonElement>('.chalie-toast__undo');

async function click(el: HTMLElement): Promise<void> {
  el.click();
  await flushPromises();
}

describe('archiving and restoring', () => {
  it('lists only the active threads, and the Archived tab counts the rest', async () => {
    total = 6;
    archivedIds = new Set([5, 2]);

    await openChat();

    expect(lists).toEqual([active(1)]);
    expect(renderedRows()).toEqual([1, 3, 4, 6]);
    expect(tab('Active').getAttribute('aria-pressed')).toBe('true');
    expect(tab('Archived').getAttribute('aria-pressed')).toBe('false');
    expect(tabLabel('Archived')).toBe('Archived · 2');
  });

  it('takes an archived thread off the list at once, without opening it, and Undo puts it back', async () => {
    total = 3;
    const session = useSessionStore();
    await openChat();

    await click(rowButton(2));

    expect(archives).toEqual([{ turnId: 2, archived: true }]);
    expect(renderedRows()).toEqual([1, 3]);
    expect(toastText()).toBe('Thread archived.');
    expect(tabLabel('Archived')).toBe('Archived · 1');
    expect(session.panelThreadId).toBeNull();

    await click(undoButton()!);

    expect(archives.at(-1)).toEqual({ turnId: 2, archived: false });
    expect(renderedRows()).toEqual([1, 2, 3]);
    expect(toastText()).toBeNull();
    expect(tabLabel('Archived')).toBe('Archived · 0');
  });

  it('says a thread still working keeps working once archived', async () => {
    total = 3;
    workingIds = new Set([2]);
    await openChat();

    await click(rowButton(2));

    expect(renderedRows()).toEqual([1, 3]);
    expect(toastText()).toBe('Archived. It keeps working in the background.');
  });

  it('lists only the archived threads under Archived, and Restore moves one back to Active', async () => {
    total = 6;
    archivedIds = new Set([5, 2]);
    await openChat();

    await click(tab('Archived'));

    expect(lists).toEqual([active(1), archivedTab(1)]);
    expect(renderedRows()).toEqual([2, 5]);
    expect(tab('Archived').getAttribute('aria-pressed')).toBe('true');
    expect(rowButton(5).getAttribute('aria-label')).toBe('Restore thread');

    await click(rowButton(5));

    expect(archives).toEqual([{ turnId: 5, archived: false }]);
    expect(renderedRows()).toEqual([2]);
    expect(toastText()).toBe('Restored to your threads.');
    expect(undoButton()).toBeNull();
    expect(tabLabel('Archived')).toBe('Archived · 1');

    await click(tab('Active'));

    expect(renderedRows()).toEqual([1, 3, 4, 5, 6]);
    expect(rowButton(5).getAttribute('aria-label')).toBe('Archive thread');
  });

  it('says nothing is archived when the Archived tab is empty', async () => {
    total = 3;
    const list = await openChat();

    await click(tab('Archived'));

    expect(renderedRows()).toEqual([]);
    expect(list.text()).toContain('Nothing archived.');
    expect(list.text()).not.toContain(EMPTY_NOTE);
  });

  it('shows only the tab chosen last when the tab changes while a page is still loading, and never says it is empty meanwhile', async () => {
    total = 30;
    archivedIds = new Set(Array.from({ length: 10 }, (_, i) => 21 + i));
    let release!: () => void;
    holdArchived = new Promise((resolve) => { release = resolve; });
    await openChat();
    expect(renderedRows()).toEqual(Array.from({ length: 10 }, (_, i) => i + 11));
    let saidEmpty = false;
    const watcher = new MutationObserver(() => {
      saidEmpty ||= (document.body.textContent ?? '').includes(EMPTY_NOTE);
    });
    watcher.observe(document.body, { childList: true, subtree: true, characterData: true });

    await click(tab('Archived'));
    await click(tab('Active'));
    release();
    await flushPromises();
    watcher.disconnect();

    expect(saidEmpty).toBe(false);
    expect(lists).toEqual([active(1), archivedTab(1), active(1)]);
    expect(batches.flat().filter((id) => archivedIds.has(id))).toEqual([]);
    expect(renderedRows()).toEqual(Array.from({ length: 10 }, (_, i) => i + 11));

    await readerReachesTop();

    expect(lists.at(-1)).toEqual(active(2));
    expect(renderedRows()).toEqual(Array.from({ length: 20 }, (_, i) => i + 1));
  });
});
