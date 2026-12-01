/**
 * The thread menu under a real mouse — feature spec, in a real browser.
 *
 * Choosing an item closes the menu, so a person's click re-renders it before
 * the click reaches the document: the item clicked has left the page by then,
 * and the menu must still count that click as its own. A click dispatched from
 * script runs every listener first and re-renders after, which is why this runs
 * in a browser and not in happy-dom. Renaming is typed on a real keyboard into
 * the field the title becomes, which shows it opens focused with its name
 * selected.
 *
 * Real throughout: the ThreadPanel, Pinia and the api layer, bundled by vite
 * with the app's own config and run in Chrome, clicked through Playwright's
 * mouse. The only fake is the backend, answered at the network; every other
 * host is refused.
 */
import { afterAll, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';
import type { Rollup } from 'vite';
import { chromium } from '@playwright/test';
import type { Browser, Page, Route } from '@playwright/test';

const ROOT = fileURLToPath(new URL('../../../', import.meta.url));
const ORIGIN = 'http://chalie.test';
const ENTRY = 'virtual:thread-menu-page';
const THREAD = 77;

/** The open thread on its own, styled and mounted as the app mounts it. */
const PAGE_SCRIPT = `
import '@chalie/shared/styles/main.scss';
import '/src/styles/interface.scss';
import { createApp, h } from 'vue';
import { createPinia } from 'pinia';
import ThreadPanel from '/src/components/conversation/ThreadPanel.vue';
import { useSessionStore } from '/src/stores/session';
const pinia = createPinia();
createApp({ render: () => h(ThreadPanel) }).use(pinia).mount('#app');
useSessionStore(pinia).openThreadPanel(${THREAD}, 'user');
`;

const CONTENT_TYPES: Record<string, string> = { '.js': 'text/javascript', '.css': 'text/css', '.woff2': 'font/woff2' };

const MODELS = [{ id: 1, name: 'Opus', model: 'claude-opus-4', context_window: 200_000 }];

let name: string;
let archived: boolean;
const posts: { path: string; body: unknown }[] = [];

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
        name: 'thread-menu-page',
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

/** The backend: the thread read, its rename and archive, and what the reply
 *  dock and the archived count read. */
function serve(route: Route): Promise<void> {
  const request = route.request();
  const url = new URL(request.url());
  if (url.origin !== ORIGIN) return route.abort();
  const file = files.get(url.pathname);
  if (file) return route.fulfill({ contentType: file.type, body: Buffer.from(file.body) });
  if (request.method() === 'POST') {
    // Opening the thread marks it read on the server. That is the panel open's
    // own bookkeeping, not something the menu sent, so it is answered but not
    // recorded — what `posts` counts stays exactly what a click cost.
    if (url.pathname === `/api/threads/read/${THREAD}`) {
      return json(route, { success: true, result: { turn_id: THREAD, unread: false } });
    }
    const body = request.postDataJSON() as Record<string, unknown>;
    posts.push({ path: url.pathname + url.search, body });
    if (url.pathname === `/api/threads/rename/${THREAD}`) {
      name = String(body.name).trim();
      return json(route, { success: true, result: { turn_id: THREAD, gist: name } });
    }
    if (url.pathname === `/api/threads/archive/${THREAD}`) {
      archived = Boolean(body.archived);
      return json(route, { success: true, result: { turn_id: THREAD, archived } });
    }
  }
  if (url.pathname === `/api/threads/${THREAD}`) {
    const at = { timestamp: '1 Jan 00:00', created_at: '2026-01-01T00:00:00Z', turn_id: THREAD };
    return json(route, {
      success: true,
      result: {
        turn_id: THREAD, gist: name, preview: 'Plan the museum trip', last_activity_at: null, working: false,
        duration_ms: 0, type: 'user', archived,
        messages: [
          { id: '770', role: 'user', content: 'Plan the museum trip', ...at },
          { id: '771', role: 'assistant', content: 'Happy to help plan it.', ...at },
        ],
      },
    });
  }
  if (url.pathname === '/api/threads/all') {
    return json(route, { success: true, result: [], pagination: { page: 1, limit: 1, total: archived ? 1 : 0 } });
  }
  if (url.pathname === '/api/projects/all') {
    return json(route, { success: true, result: [], pagination: { page: 1, limit: 100, total: 0 } });
  }
  if (url.pathname === '/api/providers/all') {
    return json(route, { success: true, result: MODELS, pagination: { page: 1, limit: 100, total: MODELS.length } });
  }
  if (url.pathname === `/api/threads/settings/${THREAD}`) {
    return json(route, { success: true, result: { provider_id: 1, thinking_level: 'auto', turn_id: THREAD } });
  }
  return json(route, { error: 'unrouted' }, 404);
}

const TRIGGER = 'button[aria-label="Thread options"]';
const MENU = '[role="menu"][aria-label="Thread options"]';
const item = (label: string) => page.getByRole('menuitem', { name: label });
const title = () => page.locator('.thread-panel__header span.thread-panel__title');

describe('the thread menu under a real mouse', () => {
  beforeAll(async () => {
    files = await bundle();
    browser = await chromium.launch({ channel: 'chrome' });
    page = await browser.newPage();
    await page.route('**/*', serve);
  }, 120_000);

  afterAll(async () => {
    await browser?.close();
  });

  beforeEach(async () => {
    name = 'Museum planning';
    archived = false;
    posts.length = 0;
    await page.goto(`${ORIGIN}/`);
    await page.locator(TRIGGER).waitFor();
    await title().filter({ hasText: 'Museum planning' }).waitFor();
  });

  it('a clicked Rename turns the title into a focused field with its name selected; what is typed over it is saved and shown', async () => {
    await page.click(TRIGGER);
    await item('Rename').click();

    const field = page.getByRole('textbox', { name: 'Thread name' });
    await field.waitFor();
    expect(await page.locator(MENU).count()).toBe(0);
    expect(await field.inputValue()).toBe('Museum planning');

    await page.keyboard.type('Saturday at the museum');
    await page.keyboard.press('Enter');

    await title().filter({ hasText: 'Saturday at the museum' }).waitFor({ timeout: 5_000 });
    expect(await field.count()).toBe(0);
    expect(posts).toEqual([{ path: `/api/threads/rename/${THREAD}?type=user`, body: { name: 'Saturday at the museum' } }]);
  });

  it('a clicked Archive files the thread and closes it', async () => {
    await page.click(TRIGGER);
    await item('Archive').click();

    await page.locator('.thread-panel').waitFor({ state: 'detached', timeout: 5_000 });
    expect(posts).toEqual([{ path: `/api/threads/archive/${THREAD}?type=user`, body: { archived: true } }]);
  });

  it('a click outside the menu closes it and sends nothing', async () => {
    await page.click(TRIGGER);
    expect(await page.locator(MENU).count()).toBe(1);

    await page.click('.thread-panel__header span.thread-panel__title');

    expect(await page.locator(MENU).count()).toBe(0);
    expect(posts).toEqual([]);
  });
});
