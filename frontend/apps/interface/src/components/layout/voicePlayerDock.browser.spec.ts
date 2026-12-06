/**
 * The TTS player in the input dock — feature spec, in a real browser.
 *
 * The player is a row of the dock, above the compose row, spanning from the mic
 * button's left edge to the send button's right edge. A play opens it only in
 * the dock of the lane the speaker button was pressed in (the main feed, or an
 * open thread's panel, marked by `data-dock-scope`), and starting a play in one
 * dock closes the player in the other. Layout needs real CSS, which is why this
 * runs in a browser and not in happy-dom.
 *
 * Real throughout: two InputDocks, a real BubbleFooter speaker button, Pinia
 * and the stylesheets, bundled by vite with the app's own config and run in
 * Chrome, clicked through Playwright's mouse. There is no backend: only the
 * page's own files are served and every other request is refused, so a started
 * play stays open in its loading or error state. Audio is not played, so what
 * the player does with sound is not covered here.
 */
import { afterAll, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';
import type { Rollup } from 'vite';
import { chromium } from '@playwright/test';
import type { Browser, Page, Route } from '@playwright/test';

const ROOT = fileURLToPath(new URL('../../../', import.meta.url));
const ORIGIN = 'http://chalie.test';
const ENTRY = 'virtual:voice-player-dock-page';
const THREAD = 7;

/** The main dock, plus a thread panel with a spoken row and its own dock, and a panel without one. */
const PAGE_SCRIPT = `
import '@chalie/shared/styles/main.scss';
import '/src/styles/interface.scss';
import { computed, createApp, h, provide } from 'vue';
import { createPinia } from 'pinia';
import InputDock from '/src/components/layout/InputDock.vue';
import BubbleFooter from '/src/components/conversation/BubbleFooter.vue';
import { HAS_DOCK } from '/src/utils/hasDock';
import { useVoiceStore } from '/src/stores/voice';

const row = (id) => ({ id: String(id), role: 'assistant', content: 'Hello', timestamp: '10:00', created_at: '2026-01-01T10:00:00Z', turn_id: null, settled: true, voice_state: 'ready' });
// A panel with no dock, providing the flag as ThreadPanel does.
const NoDockPanel = { setup(_, { slots }) { provide(HAS_DOCK, computed(() => false)); return () => h('section', { id: 'noDockPanel', 'data-dock-scope': 9 }, slots.default()); } };
const pinia = createPinia();
const app = createApp({
  render: () => h('div', [
    h('div', { id: 'mainFeed' }, [h(BubbleFooter, { message: row(1) })]),
    h(NoDockPanel, null, { default: () => [h(BubbleFooter, { message: row(3) })] }),
    h(InputDock, { dockId: 'main_dock' }),
    h('section', { id: 'threadPanel', 'data-dock-scope': ${THREAD} }, [
      h(BubbleFooter, { message: row(2) }),
      h(InputDock, { dockId: 'thread_dock', turnId: ${THREAD} }),
    ]),
  ]),
});
app.use(pinia);
useVoiceStore().available = true;
app.mount('#app');
`;

const CONTENT_TYPES: Record<string, string> = { '.js': 'text/javascript', '.css': 'text/css', '.woff2': 'font/woff2' };

type Served = Map<string, { type: string; body: string | Uint8Array }>;
let files: Served;
let browser: Browser;
let page: Page;

/** Bundle the page in memory, keyed by the path the browser asks for. */
async function bundle(): Promise<Served> {
  const result = (await build({
    root: ROOT,
    configFile: fileURLToPath(new URL('../../../vite.config.ts', import.meta.url)),
    logLevel: 'silent',
    plugins: [
      {
        name: 'voice-player-dock-page',
        resolveId: (id) => (id === ENTRY ? `\0${ENTRY}` : null),
        load: (id) => (id === `\0${ENTRY}` ? PAGE_SCRIPT : null),
      },
    ],
    build: { write: false, cssCodeSplit: false, rollupOptions: { input: ENTRY, output: { entryFileNames: 'page.js' } } },
  })) as Rollup.RollupOutput;
  const out: Served = new Map();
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

/** Only the page's own files; everything else, the API included, is refused. */
function serve(route: Route): Promise<void> {
  const url = new URL(route.request().url());
  const file = url.origin === ORIGIN ? files.get(url.pathname) : undefined;
  if (!file) return route.abort();
  return route.fulfill({ contentType: file.type, body: Buffer.from(file.body) });
}

const MAIN = '#main_dock';
const THREAD_DOCK = '#thread_dock';
const player = (dock: string): ReturnType<Page['locator']> => page.locator(`${dock} dialog.voice-player`);
const isOpen = (dock: string): Promise<boolean> => player(dock).evaluate((d) => (d as HTMLDialogElement).open);

describe('the TTS player in the input dock', () => {
  beforeAll(async () => {
    files = await bundle();
    browser = await chromium.launch({ channel: 'chrome' });
    page = await browser.newPage({ viewport: { width: 1000, height: 900 } });
    await page.route('**/*', serve);
  }, 120_000);

  afterAll(async () => {
    await browser?.close();
  });

  beforeEach(async () => {
    await page.goto(`${ORIGIN}/`);
    await page.locator(`${THREAD_DOCK} .btn-action--send`).waitFor();
    await page.locator(`${MAIN} #voiceRecBtn`).waitFor();
  });

  it('sits above the compose row and spans from the mic button to the send button', async () => {
    await page.click('#mainFeed .speech-form__act-btn--speak');
    await page.locator(`${MAIN} dialog.voice-player[open]`).waitFor();

    const box = await page.evaluate(() => {
      const rect = (sel: string): { left: number; right: number; top: number; bottom: number } => {
        const r = document.querySelector(sel)!.getBoundingClientRect();
        return { left: r.left, right: r.right, top: r.top, bottom: r.bottom };
      };
      return {
        player: rect('#main_dock dialog.voice-player'),
        mic: rect('#main_dock #voiceRecBtn'),
        send: rect('#main_dock .btn-action--send'),
        row: rect('#main_dock .input-dock__outer'),
      };
    });

    expect(Math.abs(box.player.left - box.mic.left)).toBeLessThanOrEqual(1);
    expect(Math.abs(box.player.right - box.send.right)).toBeLessThanOrEqual(1);
    expect(box.player.bottom).toBeLessThanOrEqual(box.row.top + 1);
  });

  it('a play from a thread-panel row opens only in that thread dock', async () => {
    await page.click('#threadPanel .speech-form__act-btn--speak');
    await player(THREAD_DOCK).and(page.locator('[open]')).waitFor();

    expect(await isOpen(THREAD_DOCK)).toBe(true);
    expect(await isOpen(MAIN)).toBe(false);
  });

  it('a play from the main feed opens only in the main dock', async () => {
    await page.click('#mainFeed .speech-form__act-btn--speak');
    await player(MAIN).and(page.locator('[open]')).waitFor();

    expect(await isOpen(MAIN)).toBe(true);
    expect(await isOpen(THREAD_DOCK)).toBe(false);
  });

  it('starting a play in another dock closes the first player', async () => {
    await page.click('#mainFeed .speech-form__act-btn--speak');
    await player(MAIN).and(page.locator('[open]')).waitFor();

    await page.click('#threadPanel .speech-form__act-btn--speak');
    await player(THREAD_DOCK).and(page.locator('[open]')).waitFor();
    expect(await isOpen(MAIN)).toBe(false);

    await page.click('#mainFeed .speech-form__act-btn--speak');
    await player(MAIN).and(page.locator('[open]')).waitFor();
    expect(await isOpen(THREAD_DOCK)).toBe(false);
  });

  it('a reply in a panel with no dock shows no speaker button', async () => {
    expect(await page.locator('#noDockPanel .speech-form__act-btn--copy').count()).toBe(1);
    expect(await page.locator('#noDockPanel .speech-form__act-btn--speak').count()).toBe(0);
    expect(await page.locator('#mainFeed .speech-form__act-btn--speak').count()).toBe(1);
  });
});
