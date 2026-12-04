// @vitest-environment happy-dom
/**
 * The thread list — feature spec.
 *
 * Opening the chat shows the threads in GROUPS: Uncategorised first, then every
 * project A–Z, each under its own header filled with that project's colour. A
 * group lists its 10 newest threads, newest at the BOTTOM and the page scrolled
 * to the bottom, one row each, and is read on its own — so it pages on its own:
 * "Show older" at the top of the group lists the next 10 above them, until the
 * group has none left and stops offering it. A header folds its group: the rows
 * stay mounted, and the fold is remembered for the next time the list opens. A
 * group holding no thread is not shown at all, and a thread moves to its
 * project's group when it is filed there. A thread stays on the list until it is
 * archived: a new thread is added at the bottom and rows refresh, but only
 * archiving takes one off. With no threads at all, the list says how to start
 * one. Its tabs list the active threads or the archived ones, never both, grouped
 * the same way; archiving offers Undo, and an archived thread offers Restore.
 *
 * Real throughout: ConversationFeed and the ThreadGroup and ThreadRow it renders,
 * the archiving the session store does on a thread's behalf exactly as the
 * thread menu asks for it, the projects store the group headers read, the turnDom
 * surface registry, the real Pinia stores, the toast, and the real REST wrappers
 * and shared ApiClient. Two things are stood in for. `fetch` is the network
 * boundary, answered with `total` threads, of which `archivedIds` are archived
 * and `projectOf` files under a project. The page's geometry is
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
import type { Project } from '../../api/projects';
import { upsertTurnToSurfaces } from '../../utils/turnDom';
import { useSessionStore } from '../../stores/session';

const VIEWPORT = 800;
/** Height above the first row (the list's heading). */
const HEAD_PX = 100;

/** One page of `GET /api/threads/all` a group sent: which page, which tab
 *  (`'0'` the active threads, `'1'` the archived ones) and which group —
 *  `'none'` for Uncategorised, a project id for that project's group. */
interface ListRead {
  limit: number;
  page: number;
  archived: string | null;
  project: string | null;
}

const active = (page: number, project = 'none'): ListRead => ({ limit: 10, page, archived: '0', project });
const archivedTab = (page: number, project = 'none'): ListRead => ({ limit: 10, page, archived: '1', project });

let total = 0;
let archivedIds = new Set<number>();
let workingIds = new Set<number>();
/** The person's projects, in the order the backend lists them; the store is
 *  what sorts them A–Z for the groups. */
let projects: Project[] = [];
/** The project each thread is filed under, by thread id; a thread missing from
 *  it is Uncategorised. */
let projectOf = new Map<number, number>();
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
    context_size: null,
    project_id: projectOf.get(turnId) ?? null,
    messages: [
      { id: `${turnId}0`, role: 'user', content: `Question ${turnId}`, timestamp: at, created_at: at, turn_id: turnId },
      { id: `${turnId}1`, role: 'assistant', content: `Answer ${turnId}`, timestamp: at, created_at: at, turn_id: turnId },
    ],
  };
}

/** The backend, at the network boundary: `total` threads, newest first,
 *  listed a page at a time — the active ones, the archived ones, or both, and
 *  per group — read in batches or one at a time, archived or restored one at a
 *  time, and the project listing the groups are built from. */
async function fakeBackend(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
  const url = new URL(String(input), 'http://chalie.test');
  if (url.pathname === '/api/threads/all') {
    const limit = Number(url.searchParams.get('limit'));
    const page = Number(url.searchParams.get('page'));
    const archived = url.searchParams.get('archived');
    const project = url.searchParams.get('project');
    // The Archived tab's count reads one row for its total; only pages of
    // rows are tallied.
    if (limit !== 1) lists.push({ limit, page, archived, project });
    if (archived === '1' && limit !== 1 && holdArchived) await holdArchived;
    const all = Array.from({ length: total }, (_, i) => total - i);
    const matching = all
      .filter((id) => archived === null || archivedIds.has(id) === (archived === '1'))
      // A group reads only its own threads: `'none'` the ones no project holds,
      // a project id the ones filed under it; left out, every thread.
      .filter((id) => {
        if (project === null) return true;
        return project === 'none' ? !projectOf.has(id) : projectOf.get(id) === Number(project);
      });
    return json({
      success: true,
      result: matching.slice((page - 1) * limit, page * limit)
        .map((turn_id) => ({ turn_id, last_activity_at: null, row_count: 2, preview: '', gist: null, type: 'user' })),
      pagination: { page, limit, total: matching.length },
    });
  }
  if (url.pathname === '/api/projects/all') {
    return json({ success: true, result: projects, pagination: { page: 1, limit: 100, total: projects.length } });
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
    // A thread still working is refused: the change was asked for but never
    // taken, and the backend's reason comes back as the body.
    if (archived && workingIds.has(turnId)) {
      return json({ error: 'This thread is still working. Archive it once it finishes.' }, 409);
    }
    if (archived) archivedIds.add(turnId);
    else archivedIds.delete(turnId);
    return json({ success: true, result: { turn_id: turnId, archived } });
  }
  const one = /^\/api\/threads\/(\d+)$/.exec(url.pathname);
  if (one) return json({ success: true, result: block(Number(one[1])) });
  return json({ error: 'unrouted' }, 404);
}

/** Thread ids on the list, whole list, top to bottom. */
function renderedRows(): number[] {
  return Array.from(document.querySelectorAll('.conversation-spine__turns > [data-version] [data-turn-id]'))
    .map((el) => Number(el.getAttribute('data-turn-id')));
}

/** The group whose header says `title`, whether it is folded or hidden. */
function group(title: string): HTMLElement | null {
  return (
    Array.from(document.querySelectorAll<HTMLElement>('section.thread-group'))
      .find((section) => (section.querySelector('.thread-group__title')?.textContent ?? '').trim() === title) ??
    null
  );
}

/** Thread ids one group lists, top to bottom — folded or not, since folding
 *  hides the rows with `v-show` and leaves them mounted. */
function rowsOf(title: string): number[] {
  const section = group(title);
  if (!section) throw new Error(`no group titled "${title}"; showing: ${groupTitles().join(', ') || 'nothing'}`);
  return Array.from(section.querySelectorAll('.conversation-spine__turns > [data-version] [data-turn-id]'))
    .map((el) => Number(el.getAttribute('data-turn-id')));
}

/** The titles of the groups a reader sees, top to bottom; a group holding no
 *  thread is hidden whole, header included. */
function groupTitles(): string[] {
  return Array.from(document.querySelectorAll<HTMLElement>('section.thread-group'))
    .filter((section) => section.style.display !== 'none')
    .map((section) => (section.querySelector('.thread-group__title')?.textContent ?? '').trim());
}

/** A group's fold control, and its "Show older" button (absent once the
 *  group has listed everything it has). */
function header(title: string): HTMLButtonElement | null {
  return group(title)?.querySelector<HTMLButtonElement>('.thread-group__head') ?? null;
}

function showOlder(title: string): HTMLButtonElement | null {
  return group(title)?.querySelector<HTMLButtonElement>('.thread-group__older') ?? null;
}

const groupBody = (title: string): HTMLElement | null =>
  group(title)?.querySelector<HTMLElement>('.thread-group__body') ?? null;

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

let wrapper: VueWrapper | null = null;

async function openChat(): Promise<VueWrapper> {
  wrapper = mount(ConversationFeed, { attachTo: document.body });
  await flushPromises();
  return wrapper;
}

/** Take the list down and open it again, as reloading the page does. */
async function reopenChat(): Promise<VueWrapper> {
  wrapper?.unmount();
  wrapper = null;
  return openChat();
}

const EMPTY_NOTE = 'No threads yet. Say something below to start one.';

/** Browser storage, where a fold outlives the page: the test runtime's own has
 *  no backing file (its `localStorage` is an empty object with no methods), so a
 *  working one stands in — the only thing about it a test could rely on. */
const saved = new Map<string, string>();
const testStorage = {
  getItem: (key: string): string | null => saved.get(key) ?? null,
  setItem: (key: string, value: string): void => void saved.set(key, value),
  removeItem: (key: string): void => void saved.delete(key),
  clear: (): void => saved.clear(),
};

beforeEach(() => {
  setActivePinia(createPinia());
  total = 0;
  archivedIds = new Set();
  workingIds = new Set();
  projects = [];
  projectOf = new Map();
  // Which groups are folded is remembered across page loads, so it must not
  // leak across tests either.
  vi.stubGlobal('localStorage', testStorage);
  localStorage.clear();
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

describe('showing older threads', () => {
  it('lists exactly the next 10 older threads above each time, until none are left, then offers no more', async () => {
    total = 25;
    await openChat();

    expect(showOlder('Uncategorised')).not.toBeNull();

    await click(showOlder('Uncategorised')!);

    expect(lists).toEqual([active(1), active(2)]);
    expect(batches[1]).toEqual([15, 14, 13, 12, 11, 10, 9, 8, 7, 6]);
    expect(rowsOf('Uncategorised')).toEqual(Array.from({ length: 20 }, (_, i) => i + 6));

    await click(showOlder('Uncategorised')!);

    expect(lists.at(-1)).toEqual(active(3));
    expect(rowsOf('Uncategorised')).toEqual(Array.from({ length: 25 }, (_, i) => i + 1));
    expect(showOlder('Uncategorised')).toBeNull();
  });

  it('lists nothing older until asked, wherever the reader scrolls', async () => {
    total = 60;
    await openChat();

    // To the very top, and anywhere in between: nothing pages on its own.
    moveTo(0);
    await flushPromises();
    moveTo(1000);
    await flushPromises();

    expect(lists).toHaveLength(1);
  });

  it('puts a new thread at the bottom, keeps every thread it has listed, and keeps a reader at the bottom there', async () => {
    total = 30;
    await openChat();
    await click(showOlder('Uncategorised')!);
    await click(showOlder('Uncategorised')!);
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

const toastText = (): string | null => document.querySelector('.chalie-toast span')?.textContent ?? null;
const undoButton = (): HTMLButtonElement | null => document.querySelector<HTMLButtonElement>('.chalie-toast__undo');

async function click(el: HTMLElement): Promise<void> {
  el.click();
  await flushPromises();
}

describe('grouping by project', () => {
  it('groups threads under their project, Uncategorised first and then each project A–Z, each read on its own', async () => {
    // Deliberately neither A–Z nor all one case: the store's sort is what the
    // list's order comes from.
    projects = [
      { id: 1, name: 'Zoo trip', colour: 'teal' },
      { id: 2, name: 'apartment', colour: 'blue' },
      { id: 3, name: 'Budget', colour: 'amber' },
    ];
    total = 8;
    projectOf = new Map([[1, 1], [4, 1], [2, 2], [7, 2], [5, 3]]);

    await openChat();

    expect(groupTitles()).toEqual(['Uncategorised', 'apartment', 'Budget', 'Zoo trip']);
    expect(rowsOf('Uncategorised')).toEqual([3, 6, 8]);
    expect(rowsOf('apartment')).toEqual([2, 7]);
    expect(rowsOf('Budget')).toEqual([5]);
    expect(rowsOf('Zoo trip')).toEqual([1, 4]);
    // Exactly one first page per group — the order the groups happened to
    // mount in is not the contract.
    expect(lists.map((read) => read.project).sort()).toEqual(['1', '2', '3', 'none']);
    expect(lists.every((read) => read.limit === 10 && read.page === 1 && read.archived === '0')).toBe(true);
  });

  it('fills each project header with its colour, and Uncategorised with the neutral surface', async () => {
    projects = [
      { id: 1, name: 'Trip', colour: 'teal' },
      { id: 2, name: 'Garden', colour: 'blue' },
    ];
    total = 4;
    projectOf = new Map([[1, 1], [2, 2]]);

    await openChat();

    expect(header('Uncategorised')?.getAttribute('style')).toContain('var(--surface-2)');
    expect(header('Trip')?.getAttribute('style')).toContain('var(--project-teal)');
    expect(header('Garden')?.getAttribute('style')).toContain('var(--project-blue)');
  });

  it('shows no group that holds no thread', async () => {
    projects = [
      { id: 1, name: 'Trip', colour: 'teal' },
      { id: 2, name: 'Garden', colour: 'blue' },
    ];
    total = 3;
    // Every thread is under Trip: Garden holds none, and nothing is Uncategorised.
    projectOf = new Map([[1, 1], [2, 1], [3, 1]]);

    await openChat();

    expect(groupTitles()).toEqual(['Trip']);
    expect(rowsOf('Trip')).toEqual([1, 2, 3]);
    expect(renderedRows()).toEqual([1, 2, 3]);
  });

  it('pages each group on its own', async () => {
    projects = [{ id: 1, name: 'Trip', colour: 'teal' }];
    total = 30;
    projectOf = new Map(Array.from({ length: 15 }, (_, i) => [i + 1, 1] as [number, number]));

    await openChat();

    expect(rowsOf('Trip')).toEqual(Array.from({ length: 10 }, (_, i) => i + 6));
    expect(rowsOf('Uncategorised')).toEqual(Array.from({ length: 10 }, (_, i) => i + 21));

    const asked = lists.length;
    await click(showOlder('Trip')!);

    expect(lists.slice(asked)).toEqual([active(2, '1')]);
    expect(rowsOf('Trip')).toEqual(Array.from({ length: 15 }, (_, i) => i + 1));
    // The other group was left exactly as it was.
    expect(rowsOf('Uncategorised')).toEqual(Array.from({ length: 10 }, (_, i) => i + 21));
    expect(showOlder('Trip')).toBeNull();
  });

  it('folds a group under its header, and keeps it folded next time', async () => {
    projects = [{ id: 1, name: 'Trip', colour: 'teal' }];
    total = 4;
    projectOf = new Map([[2, 1]]);

    await openChat();
    expect(header('Trip')?.getAttribute('aria-expanded')).toBe('true');

    await click(header('Trip')!);

    expect(header('Trip')?.getAttribute('aria-expanded')).toBe('false');
    expect(groupBody('Trip')?.style.display).toBe('none');
    // Folded, not thrown away: the rows stay mounted, so the group's surface
    // goes on taking threads as they arrive.
    expect(renderedRows()).toEqual([1, 3, 4, 2]);
    expect(rowsOf('Trip')).toEqual([2]);

    await reopenChat();

    expect(header('Trip')?.getAttribute('aria-expanded')).toBe('false');
    expect(header('Uncategorised')?.getAttribute('aria-expanded')).toBe('true');

    await click(header('Trip')!);
    expect(header('Trip')?.getAttribute('aria-expanded')).toBe('true');

    await reopenChat();

    expect(header('Trip')?.getAttribute('aria-expanded')).toBe('true');
  });

  it("moves a thread into its project's group when it is filed there, without touching the archive count", async () => {
    projects = [{ id: 1, name: 'Trip', colour: 'teal' }];
    total = 3;

    await openChat();

    expect(rowsOf('Uncategorised')).toEqual([1, 2, 3]);
    // Trip is a group, but an empty one, so nothing of it shows.
    expect(groupTitles()).toEqual(['Uncategorised']);

    projectOf.set(2, 1);
    upsertTurnToSurfaces({ ...block(2), project_id: 1 }, ConfigType.USER);
    await flushPromises();

    expect(rowsOf('Uncategorised')).toEqual([1, 3]);
    expect(rowsOf('Trip')).toEqual([2]);
    expect(groupTitles()).toEqual(['Uncategorised', 'Trip']);
    expect(tabLabel('Archived')).toBe('Archived · 0');

    projectOf.delete(2);
    upsertTurnToSurfaces(block(2), ConfigType.USER);
    await flushPromises();

    expect(rowsOf('Uncategorised')).toEqual([1, 2, 3]);
    expect(groupTitles()).toEqual(['Uncategorised']);
    expect(tabLabel('Archived')).toBe('Archived · 0');
  });

  it('lists a project made elsewhere once one of its threads arrives', async () => {
    total = 2;

    await openChat();

    expect(groupTitles()).toEqual(['Uncategorised']);

    // The person filed a thread under a project on another device: the thread
    // arrives, and the group it belongs under comes with it.
    total = 3;
    projects.push({ id: 9, name: 'Garden', colour: 'green' });
    projectOf.set(3, 9);
    upsertTurnToSurfaces(block(3), ConfigType.USER);
    await flushPromises();

    expect(groupTitles()).toContain('Garden');
    expect(rowsOf('Garden')).toEqual([3]);
  });

  it('groups the Archived tab the same way', async () => {
    projects = [{ id: 1, name: 'Trip', colour: 'teal' }];
    total = 6;
    archivedIds = new Set([2, 5]);
    projectOf = new Map([[5, 1]]);

    await openChat();
    await click(tab('Archived'));

    expect(groupTitles()).toEqual(['Uncategorised', 'Trip']);
    expect(rowsOf('Uncategorised')).toEqual([2]);
    expect(rowsOf('Trip')).toEqual([5]);
    expect(lists).toContainEqual(archivedTab(1, 'none'));
    expect(lists).toContainEqual(archivedTab(1, '1'));
  });
});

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

    await session.setThreadArchived(2, 'user', true);
    await flushPromises();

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

  it('refuses to archive a thread still working: it stays listed and the reason shows', async () => {
    total = 3;
    workingIds = new Set([2]);
    const session = useSessionStore();
    await openChat();

    await session.setThreadArchived(2, 'user', true);
    await flushPromises();

    expect(archives).toEqual([{ turnId: 2, archived: true }]);
    expect(renderedRows()).toEqual([1, 2, 3]);
    expect(toastText()).toBeNull();
    expect(session.errorMessage).toBe('This thread is still working. Archive it once it finishes.');
    expect(tabLabel('Archived')).toBe('Archived · 0');
  });

  it('lists only the archived threads under Archived, and Restore moves one back to Active', async () => {
    total = 6;
    archivedIds = new Set([5, 2]);
    const session = useSessionStore();
    await openChat();

    await click(tab('Archived'));

    expect(lists).toEqual([active(1), archivedTab(1)]);
    expect(renderedRows()).toEqual([2, 5]);
    expect(tab('Archived').getAttribute('aria-pressed')).toBe('true');

    await session.setThreadArchived(5, 'user', false);
    await flushPromises();

    expect(archives).toEqual([{ turnId: 5, archived: false }]);
    expect(renderedRows()).toEqual([2]);
    expect(toastText()).toBe('Restored to your threads.');
    expect(undoButton()).toBeNull();
    expect(tabLabel('Archived')).toBe('Archived · 1');

    await click(tab('Active'));

    expect(renderedRows()).toEqual([1, 3, 4, 5, 6]);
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

    await click(showOlder('Uncategorised')!);

    expect(lists.at(-1)).toEqual(active(2));
    expect(renderedRows()).toEqual(Array.from({ length: 20 }, (_, i) => i + 1));
  });
});
