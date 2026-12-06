/**
 * THE THREAD SIDEBAR IN A REAL BROWSER — feature spec.
 *
 * The unit specs can say the home list is still one instance, that it carries the
 * docked classes, that it stays out of the panel and that the panel takes a
 * docked class of its own. Only a browser can show the layout those classes ask
 * for, and the layout is what a person is judging: the list as a 280px column
 * against the left edge, the thread panel starting at that column's right border
 * and keeping the rest of the page (so the reading column inside it centres in
 * what is left), the panel's golden-ratio reading measures resolving on the prose
 * and resolving to nothing on a row of the list, the collapse and what the next
 * page reads back from storage, and below the breakpoint the same list overlaying
 * the thread under a scrim that Escape puts away.
 *
 * Real throughout: ConversationFeed and the ThreadGroup/ThreadRow it renders,
 * ThreadPanel with its own scoped placement, the real Pinia stores, the real REST
 * wrappers — bundled by vite with the app's own config, the app's own
 * stylesheet, run in Chrome. The only fake is the backend, answered at the
 * network; every other host is refused. App.vue's shell for these three things
 * (its scrim, the list mounted always and hidden by v-show, its two panels —
 * the thread's and the subagent pop-out mounted over it) is the mount, because
 * App's heartbeat and websocket connect have nothing to talk to here; the
 * directives in it are App's.
 *
 * Three of the judgements are the marks themselves rather than the placement: the
 * row of the list holding the thread that is open is marked by its fill alone
 * and by no rule down its edge, the list beside an open thread is set in points —
 * 8pt row titles on a golden line, 7pt group headers, 3pt of room in a row, and
 * nothing but the tabs where its heading used to be — and a running subagent's
 * pop-out head at a phone width holds its four controls on two lines rather than
 * running off the screen. Revert either style and its test here goes red.
 */
import { afterAll, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';
import type { Rollup } from 'vite';
import { chromium } from '@playwright/test';
import type { Browser, Page, Route } from '@playwright/test';

/** The hooks the page's own module hangs off `window` (see PAGE_SCRIPT). */
declare global {
  interface Window {
    syncViewport: () => void;
    openThread: (turnId: number) => Promise<void>;
    openDelegate: (ref: { channel: string; turn_id: number }, title: string) => Promise<void>;
  }
}

const ROOT = fileURLToPath(new URL('../../../', import.meta.url));
const ORIGIN = 'http://chalie.test';
const ENTRY = 'virtual:thread-sidebar-page';

/** The list, the open thread, the subagent pop-out over it and the scrim, as
 *  App.vue mounts and shows them: its two ThreadPanel instances, the pop-out
 *  mounted after the thread's so it paints over it. */
const PAGE_SCRIPT = `
import '@chalie/shared/styles/main.scss';
import '/src/styles/interface.scss';
import { createApp, h, withDirectives, vShow } from 'vue';
import { createPinia } from 'pinia';
import ConversationFeed from '/src/components/conversation/ConversationFeed.vue';
import ThreadPanel from '/src/components/conversation/ThreadPanel.vue';
import { useSessionStore } from '/src/stores/session';
import { useThreadSidebarStore } from '/src/stores/threadSidebar';

const pinia = createPinia();
const app = createApp({
  setup() {
    const sidebar = useThreadSidebarStore();
    const session = useSessionStore();
    window.syncViewport = () => sidebar.syncViewport();
    window.openThread = async (turnId) => {
      session.openThreadPanel(turnId, 'user');
      await new Promise((resolve) => setTimeout(resolve, 150));
    };
    // The subagent pop-out, opened the way a call pill opens it: over whatever
    // thread is already open, titled by the call that started the subagent.
    window.openDelegate = async (ref, title) => {
      session.openDelegatePanel(ref, title);
      await new Promise((resolve) => setTimeout(resolve, 150));
    };
    return { sidebar, session };
  },
  render() {
    return h('div', { class: 'app' }, [
      this.sidebar.overlay
        ? h('div', { class: 'thread-sidebar__scrim', 'aria-hidden': 'true', onClick: () => this.sidebar.closeOverlay() })
        : null,
      withDirectives(h(ConversationFeed), [[vShow, this.sidebar.visible]]),
      h(ThreadPanel),
      h(ThreadPanel, { mode: 'delegate' }),
    ]);
  },
});
app.use(pinia);
app.mount('#app');
`;

const CONTENT_TYPES: Record<string, string> = { '.js': 'text/javascript', '.css': 'text/css', '.woff2': 'font/woff2' };

// Threads 40–43, newest first; 41 and 42 are filed under project 7. 43 is
// archived, so it belongs to the Archived tab and not to the list a sidebar shows.
const PROJECTS = [{ id: 7, name: 'Client work', colour: 'clay' }];
const PROJECT_OF: Record<number, number> = { 41: 7, 42: 7 };
const AT = '2026-11-01T10:00:00Z';

/** Thread 40 is named long on purpose (94 characters): a subagent's pop-out
 *  names the thread it was opened over, and a phone's head has to hold that
 *  name without reaching off the screen. */
const LONG_THREAD_NAME = 'Compare the renewal terms in the client letter against the two questions still open about fees';
const GIST_OF: Record<number, string> = { 40: LONG_THREAD_NAME };
const gistOf = (turnId: number): string =>
  GIST_OF[turnId] ?? 'Draft the quarterly letter to the client, naming the two open questions';

function block(turnId: number) {
  return {
    turn_id: turnId,
    gist: gistOf(turnId),
    preview: `Question ${turnId}`,
    last_activity_at: AT,
    working: false,
    duration_ms: 1000,
    type: 'user',
    archived: turnId === 43,
    context_size: null,
    project_id: PROJECT_OF[turnId] ?? null,
    messages: [
      { id: `${turnId}1`, role: 'user', content: `Question ${turnId}`, timestamp: AT, created_at: AT, turn_id: turnId },
      { id: `${turnId}2`, role: 'assistant', content: `Answer ${turnId}`, timestamp: AT, created_at: AT, turn_id: turnId },
    ],
  };
}

function summary(turnId: number) {
  return {
    turn_id: turnId,
    last_activity_at: AT,
    row_count: 2,
    preview: `Question ${turnId}`,
    gist: gistOf(turnId),
    type: 'user',
    context_size: null,
    project_id: PROJECT_OF[turnId] ?? null,
  };
}

/** The subagent the pop-out is opened on, addressed by its own channel rather
 *  than a type, and the title of the call that started it — 85 characters, so
 *  the head has to make room for the subagent's name as well as its parent's.
 *  Its block comes back still `working`, which is what keeps its Stop showing. */
const DELEGATE = { channel: 'delegate:web_search', turn_id: 12 };
const DELEGATE_TITLE = 'Search every archived thread for the two open questions about the client renewal date';

function delegateBlock() {
  return {
    turn_id: DELEGATE.turn_id,
    gist: null,
    preview: DELEGATE_TITLE,
    last_activity_at: AT,
    working: true,
    duration_ms: 1000,
    type: null,
    channel: DELEGATE.channel,
    context_size: null,
    messages: [
      { id: '121', role: 'user', content: DELEGATE_TITLE, timestamp: AT, created_at: AT, turn_id: DELEGATE.turn_id },
      { id: '122', role: 'assistant', content: 'Two of them, both about the renewal date.', timestamp: AT, created_at: AT, turn_id: DELEGATE.turn_id },
    ],
  };
}

function listed(url: URL): number[] {
  const archived = url.searchParams.get('archived') === '1';
  const project = url.searchParams.get('project');
  const ids = [40, 41, 42, 43].filter((turnId) => {
    if (archived !== (turnId === 43)) return false;
    if (project === null) return true;
    return project === 'none' ? PROJECT_OF[turnId] === undefined : PROJECT_OF[turnId] === Number(project);
  });
  return ids;
}

let files: Map<string, { type: string; body: string | Uint8Array }>;
let browser: Browser;
let page: Page;

/** Bundle the page in memory, keyed by the path the browser asks for. */
async function bundle(): Promise<Map<string, { type: string; body: string | Uint8Array }>> {
  const result = (await build({
    root: ROOT,
    configFile: fileURLToPath(new URL('../../../vite.config.ts', import.meta.url)),
    logLevel: 'silent',
    plugins: [
      {
        name: 'thread-sidebar-page',
        resolveId: (id) => (id === ENTRY ? `\0${ENTRY}` : null),
        load: (id) => (id === `\0${ENTRY}` ? PAGE_SCRIPT : null),
      },
    ],
    build: { write: false, cssCodeSplit: false, rollupOptions: { input: ENTRY, output: { entryFileNames: 'page.js' } } },
  })) as Rollup.RollupOutput;
  const out = new Map<string, { type: string; body: string | Uint8Array }>();
  for (const f of result.output) {
    const type = CONTENT_TYPES[f.fileName.slice(f.fileName.lastIndexOf('.'))];
    if (!type) throw new Error(`No content type for the bundled ${f.fileName}`);
    out.set(`/${f.fileName}`, { type, body: f.type === 'chunk' ? f.code : f.source });
  }
  const styles = [...out.keys()].filter((p) => p.endsWith('.css'));
  out.set('/', {
    type: 'text/html',
    body:
      '<!doctype html><html><head>' +
      styles.map((p) => `<link rel="stylesheet" href="${p}">`).join('') +
      '</head><body><div id="app"></div><script type="module" src="/page.js"></script></body></html>',
  });
  return out;
}

function json(route: Route, body: unknown, status = 200): Promise<void> {
  return route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });
}

/** The backend: the list and its group pages, one thread, a subagent's
 *  transcript, the dock's models. */
function serve(route: Route): Promise<void> {
  const request = route.request();
  const url = new URL(request.url());
  if (url.origin !== ORIGIN) return route.abort();
  const file = files.get(url.pathname);
  if (file) return route.fulfill({ contentType: file.type, body: Buffer.from(file.body) });

  if (url.pathname === '/api/projects/all') {
    return json(route, { success: true, result: PROJECTS, pagination: { page: 1, limit: 100, total: PROJECTS.length } });
  }
  if (url.pathname === '/api/providers/all') {
    const models = [{ id: 1, name: 'Opus', model: 'claude-opus-4', context_window: 200_000 }];
    return json(route, { success: true, result: models, pagination: { page: 1, limit: 100, total: models.length } });
  }
  if (url.pathname === '/api/threads/all') {
    const limit = Number(url.searchParams.get('limit'));
    const pageNum = Number(url.searchParams.get('page'));
    const ids = listed(url);
    return json(route, {
      success: true,
      result: ids.slice((pageNum - 1) * limit, pageNum * limit).map(summary),
      pagination: { page: pageNum, limit, total: ids.length },
    });
  }
  if (url.pathname === '/api/threads/batch') {
    const ids = url.searchParams.getAll('id[]').map(Number);
    return json(route, { success: true, result: { blocks: ids.map(block) } });
  }
  const one = /^\/api\/threads\/(\d+)$/.exec(url.pathname);
  if (one) {
    // A delegate turn shares that path and is addressed by its channel instead
    // of a type — a turn id is only unique per channel.
    if (url.searchParams.get('channel') === DELEGATE.channel) {
      return json(route, { success: true, result: delegateBlock() });
    }
    return json(route, { success: true, result: block(Number(one[1])) });
  }
  const settings = /^\/api\/threads\/settings\/(-?\d+)$/.exec(url.pathname);
  if (settings) {
    return json(route, { success: true, result: { turn_id: Number(settings[1]), provider_id: 1, thinking_level: 'auto' } });
  }
  const read = /^\/api\/threads\/read\/(\d+)$/.exec(url.pathname);
  if (read) return json(route, { success: true, result: { turn_id: Number(read[1]), unread: false } });
  return json(route, { error: 'unrouted' }, 404);
}

/** Where an element sits and how it is laid out, as the browser paints it. */
function box(selector: string) {
  return page.evaluate((sel) => {
    const el = document.querySelector(sel);
    if (!el) return null;
    const rect = el.getBoundingClientRect();
    const style = getComputedStyle(el);
    return {
      x: Math.round(rect.x),
      width: Math.round(rect.width),
      right: Math.round(rect.right),
      display: style.display,
      position: style.position,
      zIndex: style.zIndex,
    };
  }, selector);
}

/** A custom property as it resolves on this element — empty when the element sits
 *  outside whatever scope defines it. */
function token(selector: string, property: string) {
  return page.evaluate(
    (args) => getComputedStyle(document.querySelector(args.selector)!).getPropertyValue(args.property).trim(),
    { selector, property },
  );
}



const FEED = '#conversationFeed';
const PANEL = '.thread-panel:not(.thread-panel--delegate)';
const TOGGLE = 'button[aria-label="Threads sidebar"]';

/** The subagent's pop-out over the thread, and the four controls of its head. */
const POP_OUT = '.thread-panel--delegate';
const BACK = `${POP_OUT} .thread-panel__back`;
const CLOSE = `${POP_OUT} .thread-panel__close`;
const TITLE = `${POP_OUT} .thread-panel__title`;
const STOP = `${POP_OUT} .thread-panel__stop`;

/** iPhone 14: the width a phone gives the page, and the height it scrolls in. */
const PHONE = { width: 390, height: 844 };

async function openPage(width: number, height = 900): Promise<void> {
  await page.setViewportSize({ width, height });
  await page.goto(`${ORIGIN}/`);
  await page.waitForSelector('.thread-row');
  await page.evaluate(() => window.syncViewport());
}

async function openThread(turnId: number): Promise<void> {
  await page.evaluate(async (id) => await window.openThread(id), turnId);
  await page.waitForSelector(PANEL);
  await page.waitForTimeout(150);
}

/** How one row of the list is marked: the fill it wears, and any rule. */
function rowMark(turnId: number) {
  return page.evaluate((id) => {
    const row = document.querySelector(`#conversationFeed .thread-row[data-turn-id="${id}"]`);
    if (!row) return null;
    const style = getComputedStyle(row);
    return {
      current: row.classList.contains('thread-row--current'),
      boxShadow: style.boxShadow,
      backgroundColor: style.backgroundColor,
    };
  }, turnId);
}

/** Where the pop-out's four head controls are painted, and the size its title
 *  and its parent button read at. A row is its rect's vertical centre: controls
 *  agree when their centres are within 2px of each other. */
function popOutHead() {
  return page.evaluate((sels) => {
    const head = document.querySelector(sels.header);
    if (!head) return null;
    const at = (selector: string) => {
      const el = document.querySelector(selector);
      if (!el) return null;
      const rect = el.getBoundingClientRect();
      return {
        left: rect.left,
        right: rect.right,
        centre: (rect.top + rect.bottom) / 2,
        label: el.getAttribute('aria-label') ?? el.textContent ?? '',
      };
    };
    const size = (selector: string) => getComputedStyle(document.querySelector(selector)!).fontSize;
    const back = at(sels.back);
    const close = at(sels.close);
    const title = at(sels.title);
    const stop = at(sels.stop);
    if (!back || !close || !title || !stop) return null;
    return {
      back,
      close,
      title,
      stop,
      titleFontSize: size(sels.title),
      backFontSize: size(sels.back),
    };
  }, { header: `${POP_OUT} .thread-panel__header`, back: BACK, close: CLOSE, title: TITLE, stop: STOP });
}

/** One typographic point, in the CSS pixels the browser resolves it to: 1pt = 96/72px. */
const POINT = 4 / 3;

/** A computed length — `10.6667px` — as a number. */
function length(value: string): number {
  return Number.parseFloat(value);
}

/** How the list is painted where it shows as a sidebar; `scope` names the list in
 *  the layout it is in (the docked column, or the overlay): every word its head
 *  paints, the type one row's title and one group header read at, and the room
 *  inside a row. */
function listMarks(scope: string) {
  return page.evaluate((root) => {
    const list = document.querySelector(root);
    if (!list) return null;
    const head = list.querySelector('.thread-list__head');
    const row = list.querySelector('.thread-row');
    const title = row ? row.querySelector('.thread-row__title') : null;
    const groupHead = list.querySelector('.thread-group__head');
    if (!head || !row || !title || !groupHead) return null;

    const painted = (el: Element) => {
      const rect = el.getBoundingClientRect();
      return { left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom };
    };

    return {
      // The heading the list used to carry, and the words its head paints now.
      hasHeading: list.querySelector('.thread-list__title') !== null,
      headWords: [head, ...Array.from(head.querySelectorAll('*'))].map((el) => (el.textContent ?? '').trim()),
      titleFontSize: getComputedStyle(title).fontSize,
      titleLineHeight: getComputedStyle(title).lineHeight,
      rowPaddingTop: getComputedStyle(row).paddingTop,
      rowPaddingBottom: getComputedStyle(row).paddingBottom,
      groupFontSize: getComputedStyle(groupHead).fontSize,
      groupPaddingTop: getComputedStyle(groupHead).paddingTop,
      list: painted(list),
    };
  }, scope);
}

type ListMarks = NonNullable<Awaited<ReturnType<typeof listMarks>>>;

/** The list's own marks, whether it is docked beside a thread or laid over one on
 *  a phone: its head says nothing but the tabs, a row's title is
 *  8pt on a golden line, the row gives that line 3pt above and below, and a
 *  group's header sits one step under its rows at 7pt with the same 3pt. Revert
 *  any one of these styles and this goes red — a unit spec cannot see any of it,
 *  because only a browser resolves points to pixels. */
function expectListMarks(marks: ListMarks): void {
  // The list names itself by being a list: the "Threads" heading is gone, and
  // nothing in its head has taken the word back.
  expect(marks.hasHeading).toBe(false);
  for (const words of marks.headWords) {
    expect(words).not.toMatch(/threads/i);
  }

  // 8pt on a 1.618 line — 10.6667px and 17.26px once the browser resolves them.
  expect(Math.abs(length(marks.titleFontSize) - 8 * POINT)).toBeLessThanOrEqual(0.01);
  expect(Math.abs(length(marks.titleLineHeight) - 8 * POINT * 1.618)).toBeLessThanOrEqual(0.05);

  // The row is its title's line and a breath: 3pt, 4px, above and below.
  expect(Math.abs(length(marks.rowPaddingTop) - 3 * POINT)).toBeLessThanOrEqual(0.01);
  expect(Math.abs(length(marks.rowPaddingBottom) - 3 * POINT)).toBeLessThanOrEqual(0.01);

  // One step under its rows, and the same room: 7pt with 3pt above.
  expect(Math.abs(length(marks.groupFontSize) - 7 * POINT)).toBeLessThanOrEqual(0.01);
  expect(Math.abs(length(marks.groupPaddingTop) - 3 * POINT)).toBeLessThanOrEqual(0.01);
}

beforeAll(async () => {
  files = await bundle();
  browser = await chromium.launch({ channel: 'chrome' });
}, 120_000);

beforeEach(async () => {
  // The slide-in is asserted mid-flight, so it must not be suppressed here.
  page = await browser.newPage({ viewport: { width: 1440, height: 900 }, reducedMotion: 'no-preference' });
  await page.route('**/*', serve);
});

afterAll(async () => {
  await browser?.close();
});

describe('the thread list beside an open thread, painted', () => {
  it('docks the list as a 280px column and starts the panel at its right border', async () => {
    await openPage(1440);
    // With no thread open the list is the page, not a column.
    expect((await box(FEED))!.position).not.toBe('fixed');

    await openThread(41);

    const feed = await box(`${FEED}.thread-list--docked`);
    const panel = await box(PANEL);
    expect(feed).not.toBeNull();
    expect(panel).not.toBeNull();
    // A fixed column of the sidebar's width against the left edge, scrolling
    // itself rather than the window, above the panel it is beside.
    expect([feed!.x, feed!.width, feed!.position]).toEqual([0, 280, 'fixed']);
    expect(Number(feed!.zIndex)).toBeGreaterThan(Number(panel!.zIndex));
    // The panel takes the whole of what is left, from the column's border to the
    // right edge — which is what keeps its reading column centred in that space.
    expect(panel!.x).toBe(280);
    // Collapse it and the panel takes the whole page: its left edge comes back by
    // exactly the column's width and its right edge never moves — the column
    // shifts the panel, it does not squeeze it.
    await page.locator(TOGGLE).first().click();
    await page.waitForTimeout(100);
    const shifted = await box(PANEL);
    expect(shifted).not.toBeNull();
    expect(panel!.x - shifted!.x).toBe(280);
    expect(shifted!.right).toBe(panel!.right);
    await page.locator(TOGGLE).first().click();
    await page.waitForTimeout(100);

    // The panel's reading measures belong to the prose: resolved on the panel,
    // resolved to nothing on a row of the list.
    expect(await token(PANEL, '--read-measure')).not.toBe('');
    expect(await token(`${FEED} .thread-row`, '--read-measure')).toBe('');

    // A row reads at 280px: its title stays inside the column and still has room.
    const row = await page.evaluate(() => {
      const el = document.querySelector('#conversationFeed .thread-row') as HTMLElement | null;
      const title = el?.querySelector('.thread-row__title') as HTMLElement | null;
      if (!el || !title) return null;
      return {
        rowRight: Math.round(el.getBoundingClientRect().right),
        titleRight: Math.round(title.getBoundingClientRect().right),
        titleWidth: Math.round(title.getBoundingClientRect().width),
      };
    });
    expect(row).not.toBeNull();
    expect(row!.rowRight).toBeLessThanOrEqual(280);
    expect(row!.titleRight).toBeLessThanOrEqual(row!.rowRight);
    expect(row!.titleWidth).toBeGreaterThan(120);

    // The thread being read is marked current in the list beside it.
    expect(
      await page.evaluate(() =>
        Array.from(document.querySelectorAll('#conversationFeed [data-turn-id]')).map(
          (el) => `${el.getAttribute('data-turn-id')}:${el.getAttribute('aria-current')}`,
        ),
      ),
    ).toContain('41:true');
  });

  it('collapses the column on the header toggle, and opens collapsed the next time', async () => {
    await openPage(1440);
    await openThread(41);

    await page.locator(TOGGLE).first().click();
    await page.waitForTimeout(100);

    expect((await box(FEED))!.display).toBe('none');
    expect((await box(PANEL))!.x).toBe(0);
    expect(await page.evaluate(() => localStorage.getItem('chalie:thread-sidebar'))).toBe('collapsed');

    // The same viewer, a new page: the choice is read back, not re-defaulted.
    await page.reload();
    await page.waitForSelector('.thread-row');
    await page.evaluate(() => window.syncViewport());
    await openThread(41);

    expect(await box(`${FEED}.thread-list--docked`)).toBeNull();
    expect((await box(FEED))!.display).toBe('none');
    expect((await box(PANEL))!.x).toBe(0);
  });

  it('keeps the overlay to its own width on a phone, leaving the scrim beside it', async () => {
    // A phone is also under the page's 640px rule that stretches the spine to
    // the full width; the overlay's own width must still win.
    await openPage(390);
    await openThread(41);
    await page.locator(TOGGLE).first().click();
    await page.waitForTimeout(400);

    const overlay = await box(`${FEED}.thread-list--overlay`);
    expect(overlay).not.toBeNull();
    // min(320px, 85vw): 320 at 390px wide, not the page's full width.
    expect([overlay!.x, overlay!.width]).toEqual([0, 320]);
    expect(await box('.thread-sidebar__scrim')).not.toBeNull();
  });

  it('overlays the thread under a scrim below the breakpoint, and Escape puts it away', async () => {
    await openPage(800);
    await openThread(41);

    // A phone opens on the thread; the list is reached on purpose.
    expect((await box(FEED))!.display).toBe('none');
    expect(await box('.thread-sidebar__scrim')).toBeNull();

    await page.locator(TOGGLE).first().click();
    await page.waitForTimeout(60);
    // It slides in from off the left edge: caught mid-animation it is still
    // outside the page.
    const midFlight = await box(`${FEED}.thread-list--overlay`);
    expect(midFlight).not.toBeNull();
    expect(midFlight!.x).toBeLessThan(0);
    await page.waitForTimeout(400);

    const overlay = await box(`${FEED}.thread-list--overlay`);
    const scrim = await box('.thread-sidebar__scrim');
    expect(overlay).not.toBeNull();
    expect(scrim).not.toBeNull();
    // Left-anchored over the thread at its own width, over a scrim that covers
    // the page and sits below it — and the thread is still open underneath.
    expect([overlay!.x, overlay!.width, overlay!.zIndex]).toEqual([0, 320, '200']);
    // The scrim covers the thread it is laid over — the panel's own box — and
    // sits one step below the list, so the list stays clickable.
    expect([scrim!.x, scrim!.zIndex]).toEqual([0, '199']);
    expect(scrim!.width).toBe((await box(PANEL))!.width);
    expect((await box(PANEL))!.display).not.toBe('none');
    expect(await page.evaluate(() => document.activeElement?.id)).toBe('conversationFeed');

    await page.keyboard.press('Escape');
    await page.waitForTimeout(100);

    expect(await box(`${FEED}.thread-list--overlay`)).toBeNull();
    expect(await box('.thread-sidebar__scrim')).toBeNull();
    expect((await box(FEED))!.display).toBe('none');
    expect((await box(PANEL))!.display).not.toBe('none');
    // Focus is back on the control that opened it.
    expect(await page.evaluate(() => document.activeElement?.getAttribute('aria-label'))).toBe('Threads sidebar');
  });

  it('marks the row of the open thread by its fill alone, with no rule down its edge', async () => {
    await openPage(1440);
    await openThread(41);

    const current = await rowMark(41);
    const other = await rowMark(40);
    expect(current).not.toBeNull();
    expect(other).not.toBeNull();

    // The thread open in the panel beside the list is the row the list marks
    // current, and the row beside it is not.
    expect([current!.current, other!.current]).toEqual([true, false]);

    // What marks it is the fill alone. A rule down the edge of the row — an
    // inset shadow standing in for a border — is a second mark the list does not
    // use: the row's own aria-current says it, and its fill shows it.
    expect(current!.boxShadow).toBe('none');
    // And the fill is what differs from the plain row beside it, so the row is
    // marked by nothing else.
    expect(current!.backgroundColor).not.toBe(other!.backgroundColor);
  });

  it('holds a running subagent\'s pop-out head to two lines at a phone width', async () => {
    await openPage(PHONE.width, PHONE.height);

    // The pop-out is an overlay: the thread it was opened over stays open under
    // it and is the thread its back button names. Both of those names are longer
    // than the phone is wide, which is what no longer fits on one line.
    await openThread(40);
    await page.evaluate(
      async (args) => await window.openDelegate(args.ref, args.title),
      { ref: DELEGATE, title: DELEGATE_TITLE },
    );
    // The subagent is still running, so its Stop is one of the head's controls.
    await page.waitForSelector(STOP);
    await page.waitForTimeout(150);

    const head = await popOutHead();
    expect(head).not.toBeNull();
    expect(head!.back.label.length).toBeGreaterThanOrEqual(80);
    expect(head!.title.label.length).toBeGreaterThanOrEqual(80);

    // Line one: the thread that launched the subagent, and the close.
    expect(Math.abs(head!.back.centre - head!.close.centre)).toBeLessThanOrEqual(2);
    // Line two, below it: the subagent's own title and its Stop.
    expect(Math.abs(head!.title.centre - head!.stop.centre)).toBeLessThanOrEqual(2);
    expect(head!.title.centre - head!.back.centre).toBeGreaterThanOrEqual(8);

    // Every one of them stays inside the phone's width — nothing is cut off.
    for (const control of [head!.back, head!.close, head!.title, head!.stop]) {
      expect(control.left).toBeGreaterThanOrEqual(0);
      expect(control.right).toBeLessThanOrEqual(PHONE.width);
    }

    // Each line steps down the type scale to fit: the title reads at body, the
    // parent button below that.
    expect(head!.titleFontSize).toBe('15px');
    expect(head!.backFontSize).toBe('12px');

    // And the page as a whole never scrolls sideways to reach any of it.
    expect(await page.evaluate(() => document.body.scrollWidth)).toBeLessThanOrEqual(PHONE.width);
  });

  it('sets the list in points beside an open thread, docked and as a phone overlay', async () => {
    // Docked: the list is a 280px column, so its type has to carry an index read
    // at a glance rather than prose.
    await openPage(1440);
    await openThread(41);

    const docked = await listMarks(`${FEED}.thread-list--docked`);
    expect(docked).not.toBeNull();
    expectListMarks(docked!);

    // The same list, the same marks, when a phone opens it over the thread.
    await openPage(PHONE.width, PHONE.height);
    await openThread(41);
    await page.locator(TOGGLE).first().click();
    await page.waitForTimeout(400); // the slide-in has landed before anything is measured

    const overlay = await listMarks(`${FEED}.thread-list--overlay`);
    expect(overlay).not.toBeNull();
    expectListMarks(overlay!);
  });
});
