import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';
import type { Rollup } from 'vite';
import { chromium } from '@playwright/test';
import type { Browser, Page, Route } from '@playwright/test';

const ROOT = fileURLToPath(new URL('../../../', import.meta.url));
const ORIGIN = 'http://chalie.test';
const ENTRY = 'virtual:question-ask-page';

const PAGE_SCRIPT = `
import '@chalie/shared/styles/main.scss';
import '/src/styles/interface.scss';
import { createApp, h } from 'vue';
import { createPinia } from 'pinia';
import { registerReplyFailureReporter, useAsksStore } from '@chalie/shared';
import { showToast } from '/src/utils/toast';
import InputDock from '/src/components/layout/InputDock.vue';
const pinia = createPinia();
registerReplyFailureReporter((message) => showToast(message));
createApp({ render: () => h(InputDock, { dockId: 'thread_dock', turnId: 7 }) }).use(pinia).mount('#app');
void useAsksStore(pinia).refreshOpen();
`;

const CONTENT_TYPES: Record<string, string> = { '.js': 'text/javascript', '.css': 'text/css', '.woff2': 'font/woff2' };

const QUESTION =
  'Before I book anything for the crossing next week I need to know which of these you would actually prefer, ' +
  'because the tide table has shifted and the early boat now leaves the harbour before anyone on the west side ' +
  'could reasonably reach it, while the late one ties up after dark in a place where you said you would rather ' +
  'not walk back alone.';

const ANSWERS: [string, string][] = [
  [
    'The 08:15 sailing',
    'It gets us there before the market closes and leaves the whole afternoon free, but someone has to be up in ' +
      'the dark driving the coast road in fog.',
  ],
  [
    'The 12:00 sailing',
    'Both of us get a normal night sleep and still arrive in time for lunch, though the return trip then lands in ' +
      'the worst of the evening traffic.',
  ],
  [
    'The 17:40 sailing',
    'It is the only one that leaves us the morning for the paperwork, but we tie up after dark and walk back along ' +
      'the harbour road without a streetlight.',
  ],
  [
    'Skip the crossing',
    'Drive around instead, which costs two hours and a toll bridge, but keeps the boat money for dinner and leaves ' +
      'every part of the day unwritten for us both.',
  ],
];

const ASK = {
  ask_id: 'q0',
  kind: 'question',
  asked_at: new Date().toISOString(),
  data: {
    question: QUESTION,
    answers: ANSWERS.map(([label, description]) => ({ label, description })),
    multi_select: false,
    origin: { type: 'user', thread_id: 7 },
  },
};

let files: Map<string, { type: string; body: string | Uint8Array }>;
let browser: Browser;
let page: Page;

async function bundle(): Promise<Map<string, { type: string; body: string | Uint8Array }>> {
  const result = (await build({
    root: ROOT,
    configFile: fileURLToPath(new URL('../../../vite.config.ts', import.meta.url)),
    logLevel: 'silent',
    plugins: [
      {
        name: 'question-ask-page',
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

function serve(route: Route): Promise<void> {
  const request = route.request();
  const url = new URL(request.url());
  if (url.origin !== ORIGIN) return route.abort();
  const file = files.get(url.pathname);
  if (file) return route.fulfill({ contentType: file.type, body: Buffer.from(file.body) });
  if (url.pathname === '/api/asks/open') {
    return json(route, { success: true, result: [ASK], pagination: { page: 1, limit: 50, total: 1 } });
  }
  return json(route, { error: 'unrouted' }, 404);
}

describe('the question card in the input dock on a phone screen', () => {
  beforeAll(async () => {
    files = await bundle();
    browser = await chromium.launch({ channel: 'chrome' });
    page = await browser.newPage({ viewport: { width: 390, height: 844 } });
    await page.route('**/*', serve);
  }, 120_000);

  afterAll(async () => {
    await browser?.close();
  });

  it('a long question card stays inside the screen, with its question and its Close button both in view', async () => {
    // Bug reported on 2026-12-06: on a phone a long question card grew past the top of the screen, hiding the question and its Close button
    await page.goto(`${ORIGIN}/`);
    await page.locator('.qcard').waitFor();

    const box = await page.evaluate(() => {
      const measure = (sel: string) => {
        const el = document.querySelector(sel) as HTMLElement;
        const rect = el.getBoundingClientRect();
        return {
          top: rect.top,
          bottom: rect.bottom,
          left: rect.left,
          right: rect.right,
          scrollHeight: el.scrollHeight,
          clientHeight: el.clientHeight,
        };
      };
      return {
        panel: measure('.qcard__panel'),
        close: measure('.qcard__panel [aria-label="Close"]'),
        heading: measure('.qcard__heading'),
        answers: measure('.qcard__answers'),
        rows: [...document.querySelectorAll('.qcard__answer')].map((el) => ({
          scrollHeight: el.scrollHeight,
          clientHeight: el.clientHeight,
        })),
      };
    });

    expect(box.panel.top).toBeGreaterThanOrEqual(0);
    expect(box.panel.bottom).toBeLessThanOrEqual(844);
    expect(box.close.top).toBeGreaterThanOrEqual(0);
    expect(box.close.bottom).toBeLessThanOrEqual(844);
    expect(box.close.left).toBeGreaterThanOrEqual(0);
    expect(box.close.right).toBeLessThanOrEqual(390);
    expect(box.heading.scrollHeight).toBeGreaterThan(box.heading.clientHeight);
    expect(box.answers.scrollHeight).toBeGreaterThan(box.answers.clientHeight);
    expect(box.rows).toHaveLength(4);
    for (const row of box.rows) expect(row.scrollHeight).toBeLessThanOrEqual(row.clientHeight);
  });
});
