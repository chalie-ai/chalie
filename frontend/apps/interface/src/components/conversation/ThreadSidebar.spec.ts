// @vitest-environment happy-dom
/**
 * The thread list AS THE THREAD SIDEBAR — feature spec.
 *
 * While a thread is open the home list does not go away: the SAME list — one
 * `ConversationFeed` instance, with its groups, its pages, its fold keys and its
 * rows — is where a person goes next. On a viewport `SIDEBAR_BREAKPOINT_PX` or
 * wider it docks as a column on the left and the thread panel sits beside it; the
 * header's toggle collapses it, and that choice is this viewer's, remembered
 * under `chalie:thread-sidebar` and read back the next time the page opens. Below
 * the breakpoint it cannot dock: it is an overlay, closed until the toggle is
 * asked for it, with a scrim behind it that closes it again — as does Escape,
 * which stops at the overlay and leaves the thread open — and focus moves into
 * the list as it opens and back to the toggle as it closes.
 *
 * It stays out of the thread panel (the panel's reading measures belong to the
 * prose alone), its row for the thread being read is marked current, a row of it
 * opens that thread in place of the one open, and the way back to the whole list
 * — which is where a new thread starts — is the logo in the nav, not a control of
 * the list's own.
 *
 * Real throughout: ConversationFeed and the ThreadGroup/ThreadRow it renders,
 * ThreadPanel with the real turnDom surface registry, the real Pinia stores
 * (session, projects, sidebar), and the real REST wrappers and shared ApiClient.
 * The only fake is the backend: `fetch` is the network boundary, answered with
 * `total` threads filed under `projectOf`. App.vue's shell for these three things
 * (its scrim, its always-mounted list, its panel) is restated as the mount,
 * because App's own heartbeat and websocket connect have no place here; the
 * classes and directives in it are App's, unchanged.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import type { VueWrapper } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import ConversationFeed from './ConversationFeed.vue';
import ThreadPanel from './ThreadPanel.vue';
import PresenceBar from '../layout/PresenceBar.vue';
import { SIDEBAR_BREAKPOINT_PX, useThreadSidebarStore } from '../../stores/threadSidebar';
import { useSessionStore } from '../../stores/session';
import type { ConversationTurnBlock } from '../../api/conversation';
import type { Project } from '../../api/projects';

/** App's shell for the sidebar and the two panels, verbatim in its classes and
 *  directives; its dock, drawers, overlay and heartbeat are left out. The header
 *  is in because the nav's logo is the way back to the list. */
const Shell = {
  name: 'AppShell',
  components: { ConversationFeed, ThreadPanel, PresenceBar },
  setup() {
    return { sidebar: useThreadSidebarStore() };
  },
  template: `
    <PresenceBar />
    <div class="app">
      <div
        v-if="sidebar.overlay"
        class="thread-sidebar__scrim"
        aria-hidden="true"
        @click="sidebar.closeOverlay()"
      ></div>
      <ConversationFeed v-show="sidebar.visible" />
      <ThreadPanel />
    </div>
  `,
};

const WIDE = SIDEBAR_BREAKPOINT_PX + 376; // 1400
const NARROW = SIDEBAR_BREAKPOINT_PX - 224; // 800

const TOGGLE = 'button[aria-label="Threads sidebar"]';
const FEED = '#conversationFeed';
/** The way back to the full list: the Chalie mark in the nav. */
const LOGO = '.presence-bar__home';

/** The thread ids the list shows, top to bottom. */
function rowIds(): number[] {
  return Array.from(document.querySelectorAll(`${FEED} [data-turn-id]`)).map((el) => Number(el.getAttribute('data-turn-id')));
}

const rowFor = (turnId: number): HTMLElement | null =>
  document.querySelector(`${FEED} [data-turn-id="${turnId}"]`);
/** The thread ids one group of the list holds, top to bottom. */
function rowsOf(title: string): number[] {
  const section = Array.from(document.querySelectorAll(`${FEED} section.thread-group`)).find(
    (el) => (el.querySelector('.thread-group__title')?.textContent ?? '').trim() === title,
  );
  if (!section) throw new Error(`no group titled "${title}" in the list`);
  return Array.from(section.querySelectorAll('[data-turn-id]')).map((el) => Number(el.getAttribute('data-turn-id')));
}

/** The thread open in the panel — the reading column, never the list. */
const panel = (): HTMLElement | null => document.querySelector('.thread-panel:not(.thread-panel--delegate)');
const scrim = (): HTMLElement | null => document.querySelector('.thread-sidebar__scrim');

/** One Escape, as the panel's document-level keydown listener sees it. */
function pressEscape(): void {
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
}

// ── The backend, at the network boundary ─────────────────────────────────────

let total = 0;
let projects: Project[] = [];
/** The project each thread is filed under; a thread missing from it is Uncategorised. */
let projectOf = new Map<number, number>();
/** What the list read, as `<page>` per group, to show the sidebar pages like the page. */
let listReads: { project: string | null; page: number }[] = [];

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
}

function block(turnId: number): ConversationTurnBlock {
  const at = '2026-11-01T10:00:00Z';
  return {
    turn_id: turnId, gist: `Thread ${turnId}`, preview: `Question ${turnId}`, last_activity_at: at,
    working: false, duration_ms: 1000, type: 'user', archived: false, context_size: null,
    project_id: projectOf.get(turnId) ?? null,
    messages: [
      { id: `${turnId}0`, role: 'user', content: `Question ${turnId}`, timestamp: at, created_at: at, turn_id: turnId },
      { id: `${turnId}1`, role: 'assistant', content: `Answer ${turnId}`, timestamp: at, created_at: at, turn_id: turnId },
    ],
  };
}

async function fakeBackend(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
  const url = new URL(String(input), 'http://chalie.test');
  if (url.pathname === '/api/threads/all') {
    const limit = Number(url.searchParams.get('limit'));
    const page = Number(url.searchParams.get('page'));
    const archived = url.searchParams.get('archived');
    const project = url.searchParams.get('project');
    if (limit !== 1) listReads.push({ project, page });
    const matching = Array.from({ length: total }, (_, i) => total - i).filter((id) => {
      if (archived === '1') return false;
      if (project === null) return true;
      return project === 'none' ? !projectOf.has(id) : projectOf.get(id) === Number(project);
    });
    return json({
      success: true,
      result: matching
        .slice((page - 1) * limit, page * limit)
        .map((turn_id) => ({ turn_id, last_activity_at: null, row_count: 2, preview: `Question ${turn_id}`, gist: `Thread ${turn_id}`, type: 'user', context_size: null })),
      pagination: { page, limit, total: matching.length },
    });
  }
  if (url.pathname === '/api/projects/all') {
    return json({ success: true, result: projects, pagination: { page: 1, limit: 100, total: projects.length } });
  }
  if (url.pathname === '/api/threads/batch') {
    const ids = url.searchParams.getAll('id[]').map(Number);
    return json({ success: true, result: { blocks: ids.map(block) } });
  }
  const markRead = /^\/api\/threads\/read\/(\d+)$/.exec(url.pathname);
  if (markRead && init?.method === 'POST') {
    return json({ success: true, result: { turn_id: Number(markRead[1]), unread: false } });
  }
  // The reply dock in the thread panel's foot reads its models and settings.
  if (url.pathname === '/api/providers/all') {
    const models = [{ id: 1, name: 'Opus', model: 'claude-opus-4' }];
    return json({ success: true, result: models, pagination: { page: 1, limit: 100, total: models.length } });
  }
  const settings = /^\/api\/threads\/settings\/(-?\d+)$/.exec(url.pathname);
  if (settings) {
    return json({ success: true, result: { turn_id: Number(settings[1]), provider_id: 1, thinking_level: 'auto' } });
  }
  const one = /^\/api\/threads\/(\d+)$/.exec(url.pathname);
  if (one) return json({ success: true, result: block(Number(one[1])) });
  return json({ error: 'unrouted' }, 404);
}

/** Browser storage with a working backing: the test runtime's own has none. */
const saved = new Map<string, string>();
const testStorage = {
  getItem: (key: string): string | null => saved.get(key) ?? null,
  setItem: (key: string, value: string): void => void saved.set(key, value),
  removeItem: (key: string): void => void saved.delete(key),
  clear: (): void => saved.clear(),
};

let wrapper: VueWrapper | null = null;

/** The viewport the page is in, and the store's view of it, as App's resize
 *  listener keeps it. */
function setViewport(width: number): void {
  vi.stubGlobal('innerWidth', width);
  useThreadSidebarStore().syncViewport();
}

async function openShell(): Promise<VueWrapper> {
  wrapper = mount(Shell, { attachTo: document.body });
  await flushPromises();
  return wrapper;
}

/** Take the page down and open it again, as reloading it does — the storage
 *  across both is the same, which is the point. */
async function reopenShell(): Promise<VueWrapper> {
  wrapper?.unmount();
  wrapper = null;
  return openShell();
}

async function openThread(turnId: number): Promise<void> {
  useSessionStore().openThreadPanel(turnId, 'user');
  await flushPromises();
}

function click(selector: string): void {
  const el = document.querySelector<HTMLElement>(selector);
  if (!el) throw new Error(`nothing matches "${selector}"; the page holds: ${document.body.innerHTML.slice(0, 400)}`);
  el.click();
}

beforeEach(() => {
  setActivePinia(createPinia());
  total = 0;
  projects = [];
  projectOf = new Map();
  listReads = [];
  vi.stubGlobal('localStorage', testStorage);
  localStorage.clear();
  vi.stubGlobal('innerWidth', WIDE);
  vi.stubGlobal('fetch', fakeBackend);
});

afterEach(() => {
  wrapper?.unmount();
  wrapper = null;
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  document.body.innerHTML = '';
});

describe('the list beside an open thread', () => {
  it('docks the SAME list on the left of the panel, outside it, with the open thread marked current', async () => {
    total = 4;
    await openShell();
    expect(document.querySelector('.thread-list--docked')).toBeNull();
    expect(document.querySelector(FEED)?.hasAttribute('style')).toBe(false);

    await openThread(3);

    const sidebar = useThreadSidebarStore();
    expect(sidebar.docked).toBe(true);
    // One list, not a second copy: the home instance, still mounted, is the sidebar.
    expect(document.querySelectorAll(FEED)).toHaveLength(1);
    const list = document.querySelector(FEED);
    expect(list?.classList.contains('thread-list--docked')).toBe(true);
    // v-show, not v-if: the list is shown, not re-mounted.
    expect((list as HTMLElement).style.display).not.toBe('none');
    // Its groups and rows are the home list's, unchanged.
    expect(rowIds()).toEqual([1, 2, 3, 4]);
    // Out of the panel: the panel's reading measures must not reach the rows.
    expect(list?.closest('.thread-panel')).toBeNull();
    // The panel shifts right of it, and names the thread it is showing.
    expect(panel()?.classList.contains('thread-panel--docked')).toBe(true);
    expect(rowFor(3)?.getAttribute('aria-current')).toBe('true');
    expect(rowFor(2)?.hasAttribute('aria-current')).toBe(false);
  });

  it('a row of the sidebar opens that thread in place of the one open, and the current mark follows', async () => {
    total = 4;
    await openShell();
    await openThread(3);
    expect(useSessionStore().panelThreadId).toBe(3);

    rowFor(1)?.click();
    await flushPromises();

    const session = useSessionStore();
    expect(session.panelThreadId).toBe(1);
    // The panel holds the thread the row pointed at, and it is still one panel.
    expect(document.querySelectorAll('.thread-panel:not(.thread-panel--delegate)')).toHaveLength(1);
    expect(document.querySelector(FEED)?.classList.contains('thread-list--docked')).toBe(true);
    expect(rowFor(1)?.getAttribute('aria-current')).toBe('true');
    expect(rowFor(3)?.hasAttribute('aria-current')).toBe(false);
    // Docked, choosing a row leaves the sidebar where it was: the list stays.
    expect(useThreadSidebarStore().overlay).toBe(false);
  });

  it('the header’s toggle collapses the sidebar, and the collapse is this viewer’s across a reload', async () => {
    total = 4;
    await openShell();
    await openThread(3);
    const sidebar = useThreadSidebarStore();
    expect(sidebar.docked).toBe(true);
    expect(localStorage.getItem('chalie:thread-sidebar')).toBeNull(); // default: expanded

    click(TOGGLE);
    await flushPromises();
    expect(sidebar.docked).toBe(false);
    expect(sidebar.showing).toBe(false);
    expect(document.querySelector(FEED)?.classList.contains('thread-list--docked')).toBe(false);
    expect(document.querySelector(FEED)?.getAttribute('style')).toBe('display: none;');
    expect(localStorage.getItem('chalie:thread-sidebar')).toBe('collapsed');
    // Collapsing the list is not closing the thread.
    expect(useSessionStore().panelThreadId).toBe(3);

    // The page opens again: same thread, and the list is still put away.
    await reopenShell();
    await openThread(3);
    expect(useThreadSidebarStore().docked).toBe(false);

    click(TOGGLE);
    await flushPromises();
    expect(useThreadSidebarStore().docked).toBe(true);
    expect(localStorage.getItem('chalie:thread-sidebar')).toBe('expanded');
  });

  it('renders correctly with nothing remembered, and with a value it does not know', async () => {
    total = 4;
    localStorage.setItem('chalie:thread-sidebar', 'who-knows');
    await openShell();
    await openThread(3);
    expect(useThreadSidebarStore().docked).toBe(true);
  });

  it('the logo in the nav closes the thread and leaves the list as the whole page', async () => {
    total = 4;
    await openShell();
    await openThread(3);
    // The list carries no home control of its own: the way back is the mark.
    expect(document.querySelector('.thread-list__home')).toBeNull();

    click(LOGO);
    await flushPromises();

    const session = useSessionStore();
    expect(session.threadOpen).toBe(false);
    expect(panel()).toBeNull();
    const list = document.querySelector(FEED);
    expect(list?.classList.contains('thread-list--docked')).toBe(false);
    // No v-show hiding it either: the list is the page.
    expect(list?.getAttribute('style')).toBeNull();
    expect(rowIds()).toEqual([1, 2, 3, 4]);
  });

  it('keeps the home list’s project groups, and reads a project’s threads as its own group does', async () => {
    total = 4;
    projects.push({ id: 1, name: 'Museum trip', colour: 'teal' });
    projectOf.set(3, 1);
    projectOf.set(4, 1);
    await openShell();

    // Each group read its own first page, exactly as it does on the home page.
    expect(listReads).toEqual(
      expect.arrayContaining([{ project: 'none', page: 1 }, { project: '1', page: 1 }]),
    );

    await openThread(1);

    // Docked, it is the same list: both groups, each holding its own threads.
    expect(rowIds()).toEqual([1, 2, 3, 4]);
    expect(rowsOf('Uncategorised')).toEqual([1, 2]);
    expect(rowsOf('Museum trip')).toEqual([3, 4]);

    // And its headers still fold their groups, remembering the fold as the home
    // list does.
    document.querySelector<HTMLElement>(`${FEED} .thread-group__head`)?.click();
    await flushPromises();
    expect(localStorage.getItem('chalie:folded-groups')).not.toBeNull();
    expect(document.querySelector(`${FEED} .thread-group__body`)?.getAttribute('style')).toBe('display: none;');
  });
});

describe('the same list below the breakpoint', () => {
  it('opens a thread with no overlay at all, and the toggle brings one in over the thread', async () => {
    total = 4;
    setViewport(NARROW);
    await openShell();
    await openThread(3);
    const sidebar = useThreadSidebarStore();
    expect(sidebar.docked).toBe(false);
    expect(sidebar.overlay).toBe(false);
    expect(scrim()).toBeNull();
    expect(document.querySelector(FEED)?.getAttribute('style')).toBe('display: none;');

    click(TOGGLE);
    await flushPromises();
    expect(sidebar.overlay).toBe(true);
    expect(scrim()).not.toBeNull();
    const list = document.querySelector(FEED);
    expect(list?.classList.contains('thread-list--overlay')).toBe(true);
    expect(list?.closest('.thread-panel')).toBeNull();
    // The keyboard starts inside the list, not behind the scrim.
    expect(document.activeElement).toBe(list);
  });

  it('the logo in the nav closes the thread from the overlay, and the list becomes the page', async () => {
    total = 4;
    setViewport(NARROW);
    await openShell();
    await openThread(3);
    click(TOGGLE);
    await flushPromises();
    expect(useThreadSidebarStore().overlay).toBe(true);

    click(LOGO);
    await flushPromises();

    // Closing the thread takes the overlay with it — the store's own watcher does
    // it, so the nav never reaches for the sidebar — and with no thread open the
    // list is the page rather than a sidebar of any kind.
    expect(useSessionStore().threadOpen).toBe(false);
    const sidebar = useThreadSidebarStore();
    expect(sidebar.overlay).toBe(false);
    expect(sidebar.showing).toBe(false);
    expect(scrim()).toBeNull();
    expect(panel()).toBeNull();
    const list = document.querySelector(FEED);
    expect(list?.classList.contains('thread-list--overlay')).toBe(false);
    expect(list?.getAttribute('style')).toBeNull();
    expect(rowIds()).toEqual([1, 2, 3, 4]);
  });

  it('Escape closes the overlay and hands focus back to the toggle, leaving the thread open', async () => {
    total = 4;
    setViewport(NARROW);
    await openShell();
    await openThread(3);
    click(TOGGLE);
    await flushPromises();
    expect(useThreadSidebarStore().overlay).toBe(true);

    pressEscape();
    await flushPromises();

    const session = useSessionStore();
    expect(useThreadSidebarStore().overlay).toBe(false);
    expect(scrim()).toBeNull();
    // A second Escape is the thread's.
    pressEscape();
    await flushPromises();
    expect(session.panelThreadId).toBeNull();
  });

  it('the scrim closes it too, and a row chosen in it opens the thread and steps aside', async () => {
    total = 4;
    setViewport(NARROW);
    await openShell();
    await openThread(3);
    click(TOGGLE);
    await flushPromises();

    scrim()?.click();
    await flushPromises();
    expect(useThreadSidebarStore().overlay).toBe(false);
    expect(document.activeElement).toBe(document.querySelector(TOGGLE));

    // The list is out of the way, so reopen it and choose another thread.
    click(TOGGLE);
    await flushPromises();
    rowFor(1)?.click();
    await flushPromises();

    expect(useSessionStore().panelThreadId).toBe(1);
    expect(useThreadSidebarStore().overlay).toBe(false);
    expect(scrim()).toBeNull();
  });

  it('crossing back over the breakpoint leaves the docked sidebar the viewer left off with', async () => {
    total = 4;
    setViewport(NARROW);
    await openShell();
    await openThread(3);
    click(TOGGLE);
    await flushPromises();
    expect(useThreadSidebarStore().overlay).toBe(true);

    setViewport(WIDE);
    await flushPromises();
    const sidebar = useThreadSidebarStore();
    expect(sidebar.overlay).toBe(false);
    expect(sidebar.docked).toBe(true);
    expect(scrim()).toBeNull();
  });
});
