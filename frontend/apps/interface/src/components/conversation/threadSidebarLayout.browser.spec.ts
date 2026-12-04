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
 * (its scrim, the list mounted always and hidden by v-show, its panel) is the
 * mount, because App's heartbeat and websocket connect have nothing to talk to
 * here; the directives in it are App's.
 */
import { afterAll, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';
import type { Rollup } from 'vite';
import { chromium } from '@playwright/test';
import type { Browser, Page, Route } from '@playwright/test';

/** The two hooks the page's own module hangs off `window` (see PAGE_SCRIPT). */
declare global {
  interface Window {
    syncViewport: () => void;
    openThread: (turnId: number) => Promise<void>;
  }
}

const ROOT = fileURLToPath(new URL('../../../', import.meta.url));
const ORIGIN = 'http://chalie.test';
const ENTRY = 'virtual:thread-sidebar-page';

/** The list, the open thread and the scrim, as App.vue mounts and shows them. */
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
    return { sidebar, session };
  },
  render() {
    return h('div', { class: 'app' }, [
      this.sidebar.overlay
        ? h('div', { class: 'thread-sidebar__scrim', 'aria-hidden': 'true', onClick: () => this.sidebar.closeOverlay() })
        : null,
      withDirectives(h(ConversationFeed), [[vShow, this.sidebar.visible]]),
      h(ThreadPanel),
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

function block(turnId: number) {
  return {
    turn_id: turnId,
    gist: 'Draft the quarterly letter to the client, naming the two open questions',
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
    gist: 'Draft the quarterly letter to the client, naming the two open questions',
    type: 'user',
    context_size: null,
    project_id: PROJECT_OF[turnId] ?? null,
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

/** The backend: the list and its group pages, one thread, the dock's models. */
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
  if (one) return json(route, { success: true, result: block(Number(one[1])) });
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

async function openPage(width: number): Promise<void> {
  await page.setViewportSize({ width, height: 900 });
  await page.goto(`${ORIGIN}/`);
  await page.waitForSelector('.thread-row');
  await page.evaluate(() => window.syncViewport());
}

async function openThread(turnId: number): Promise<void> {
  await page.evaluate(async (id) => await window.openThread(id), turnId);
  await page.waitForSelector(PANEL);
  await page.waitForTimeout(150);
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
});
