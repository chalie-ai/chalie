import { afterAll, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';
import { chromium } from '@playwright/test';
import type { Browser, Page, Route } from '@playwright/test';

const ROOT = fileURLToPath(new URL('../../../', import.meta.url));
const ORIGIN = 'http://chalie.test';
const ENTRY = 'virtual:phone-viewport-page';

const PHONE = { width: 390, height: 844 };

const LONG_URL = `https://chalie.example/${'unbreakablepathsegment'.repeat(12)}`.slice(0, 200);

const LONG_EMAIL = `adeleling${'branchofficenotifications'.repeat(3)}branchofficenotificat@chalie.example`;

const LONG_PHONE = `+447700900${'1'.repeat(30)}`;

const WIDE_CELL = 'unbreakabletablecell'.repeat(4);

const WIDE_COLUMNS = 24;

const row = (tag: string) =>
  `<tr>${Array.from({ length: WIDE_COLUMNS }, (_, column) => `<${tag}>${WIDE_CELL}${column}</${tag}>`).join('')}</tr>`;

const WIDE_REPLY = [
  '<p>A reply wider than the screen it arrived on.</p>',
  `<table><thead>${row('th')}</thead><tbody>${row('td')}</tbody></table>`,
  `<img src="${ORIGIN}/panorama-1200.svg" alt="A panorama 1200 pixels wide">`,
  `<p>${LONG_URL}</p>`,
].join('\n');

const PANORAMA_1200 =
  '<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="800" viewBox="0 0 1200 800">' +
  '<rect width="1200" height="800" fill="#7A2430"/></svg>';
const PREVIEW_1200 =
  '<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0" viewBox="0 0 1200 800">' +
  '<rect width="1200" height="800" fill="#1F4A86"/></svg>';

const PAGE_SCRIPT = `
import '@chalie/shared/styles/main.scss';
import '/src/styles/interface.scss';
import '/src/styles/conversation.scss';
import '/src/styles/rich-card-base.scss';
import { createApp, h } from 'vue';
import { createPinia } from 'pinia';
import { AskCodeEntry } from '@chalie/shared';
import ChalieBubble from '/src/components/conversation/ChalieBubble.vue';
import ImagePreviewCard from '/src/components/rich/ImagePreviewCard.vue';
import ContactsCard from '/src/components/rich/ContactsCard.vue';
import InputDock from '/src/components/layout/InputDock.vue';

const at = '2026-11-01T10:00:00Z';
const reply = {
  id: 'r1',
  role: 'assistant',
  content: ${JSON.stringify(WIDE_REPLY)},
  timestamp: at,
  created_at: at,
};

createApp({
  render: () => h('div', { class: 'conversation-spine' }, [
    h(ChalieBubble, { message: reply }),
    h(ImagePreviewCard, {
      payload: { url: '${ORIGIN}/preview-1200.svg', alt: 'preview', subtitle: 'A card image 1200 pixels wide' },
    }),
    h(ContactsCard, {
      payload: {
        contact: {
          fn: 'Adéla Ling',
          title: 'Branch office',
          emails: [{ value: ${JSON.stringify(LONG_EMAIL)} }],
          phones: [{ value: ${JSON.stringify(LONG_PHONE)} }],
        },
      },
    }),
    h(AskCodeEntry, { ask: { ask_id: 'c1', kind: 'code', asked_at: at, data: { service: 'unifi', origin: null } } }),
    h(InputDock, { dockId: 'main_dock' }),
  ]),
})
  .use(createPinia())
  .mount('#app');
`;

const MODELS = [{ id: 1, name: 'Opus', model: 'claude-opus-4', context_window: 200_000 }];

const CONTENT_TYPES: Record<string, string> = {
  '.js': 'text/javascript',
  '.mjs': 'text/javascript',
  '.css': 'text/css',
  '.woff2': 'font/woff2',
};

let files: Map<string, { type: string; body: string | Uint8Array }>;
let browser: Browser;
let page: Page;

async function bundle(): Promise<Map<string, { type: string; body: string | Uint8Array }>> {
  const result = await build({
    root: ROOT,
    configFile: fileURLToPath(new URL('../../../vite.config.ts', import.meta.url)),
    logLevel: 'silent',
    plugins: [
      {
        name: 'phone-viewport-page',
        resolveId: (id) => (id === ENTRY ? `\0${ENTRY}` : null),
        load: (id) => (id === `\0${ENTRY}` ? PAGE_SCRIPT : null),
      },
    ],
    build: {
      write: false,
      cssCodeSplit: false,
      rollupOptions: { input: ENTRY, output: { entryFileNames: 'page.js' } },
    },
  });
  if (!('output' in result)) throw new Error('vite build returned a watcher, not a bundle');

  const out = new Map<string, { type: string; body: string | Uint8Array }>();
  for (const asset of result.output) {
    const type = CONTENT_TYPES[asset.fileName.slice(asset.fileName.lastIndexOf('.'))];
    if (!type) throw new Error(`No content type for the bundled ${asset.fileName}`);
    out.set(`/${asset.fileName}`, {
      type,
      body: asset.type === 'chunk' ? asset.code : (asset.source as string | Uint8Array),
    });
  }
  const styles = [...out.keys()].filter((path) => path.endsWith('.css'));
  out.set('/', {
    type: 'text/html',
    body:
      '<!doctype html><html><head>' +
      styles.map((path) => `<link rel="stylesheet" href="${path}">`).join('') +
      '</head><body><div id="app"></div><script type="module" src="/page.js"></script></body></html>',
  });
  return out;
}

function serve(route: Route): Promise<void> {
  const url = new URL(route.request().url());
  if (url.origin !== ORIGIN) return route.abort();
  const file = files.get(url.pathname);
  if (file) return route.fulfill({ contentType: file.type, body: Buffer.from(file.body) });
  if (url.pathname === '/panorama-1200.svg') {
    return route.fulfill({ contentType: 'image/svg+xml', body: PANORAMA_1200 });
  }
  if (url.pathname === '/preview-1200.svg') {
    return route.fulfill({ contentType: 'image/svg+xml', body: PREVIEW_1200 });
  }
  if (url.pathname === '/api/providers/available') {
    return route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        success: true,
        result: MODELS,
        pagination: { page: 1, limit: 100, total: MODELS.length },
      }),
    });
  }
  if (url.pathname === '/api/threads/settings/-1') {
    return route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({ success: true, result: { thread_id: -1, provider_id: 1, thinking_level: 'medium' } }),
    });
  }
  return route.abort();
}

const BUBBLE = '.speech-form--chalie';
const MARKUP = `${BUBBLE} .chalie-markup`;
const TABLE = `${MARKUP} .chalie-table`;
const CARD = '.rich-card.ct';

function right(selector: string, within?: string): Promise<number> {
  return page.evaluate(
    (path) => (document.querySelector(path) as Element).getBoundingClientRect().right,
    within ? `${within} ${selector}` : selector,
  );
}

function overflowX(selector: string): Promise<{ box: number; content: number }> {
  return page.evaluate((path) => {
    const element = document.querySelector(path) as HTMLElement;
    return { box: element.clientWidth, content: element.scrollWidth };
  }, selector);
}

function contentWidth(): Promise<{ body: number; document: number }> {
  return page.evaluate(() => ({
    body: document.body.scrollWidth,
    document: document.documentElement.scrollWidth,
  }));
}

beforeAll(async () => {
  files = await bundle();
  browser = await chromium.launch({ channel: 'chrome' });
}, 180_000);

beforeEach(async () => {
  page = await browser.newPage({ viewport: PHONE });
  await page.route('**/*', serve);
  await page.goto(`${ORIGIN}/`);
  await page.evaluate((selector) => document.querySelector(selector)?.scrollIntoView(), `${MARKUP} img`);
  await page.waitForFunction(
    (selector) => {
      const image = document.querySelector(selector);
      return image instanceof HTMLImageElement && image.naturalWidth === 1200;
    },
    `${MARKUP} img`,
  );
  await page.waitForFunction(
    (selector) => {
      const image = document.querySelector(selector);
      return image instanceof HTMLImageElement && image.complete;
    },
    '.image-preview-card__img',
  );
  await page.waitForSelector('#main_dock .input-dock__textarea');
  await page.waitForSelector('.activity__code-input');
});

afterAll(async () => {
  await browser?.close();
});

describe('the chat inside 390px', () => {
  it('keeps a 24-column table and a 1200px image inside the reply they arrived in', async () => {
    // Bug reported on 2026-12-06: on a phone a wide table and a large image in a reply ran past the screen edge
    const bubble = await right(BUBBLE);
    const table = await right('.chalie-table', MARKUP);
    const image = await right('img', MARKUP);
    const page_ = await contentWidth();

    expect(page_.body).toBeLessThanOrEqual(PHONE.width);
    expect(page_.document).toBeLessThanOrEqual(PHONE.width);

    expect(table).toBeLessThanOrEqual(bubble);
    const scroll = await overflowX(TABLE);
    expect(scroll.content).toBeGreaterThan(scroll.box);

    expect(image).toBeLessThanOrEqual(bubble);
  });

  it('keeps a card image inside the card that frames it', async () => {
    // Bug reported on 2026-12-06: on a phone an image card's picture ran past the card and the screen edge
    const card = await right('.image-preview-card');
    const image = await right('.image-preview-card__img', '.image-preview-card');

    expect(image).toBeLessThanOrEqual(card);
  });

  it('keeps a 120-character e-mail and a long number inside the contact card', async () => {
    // Bug reported on 2026-12-06: on a phone long contact details ran past the contact card
    const card = await right(CARD);
    const pastCard = await page.evaluate((selector) => {
      const cardRight = document.querySelector(selector)!.getBoundingClientRect().right;
      return Array.from(document.querySelectorAll(`${selector} .ct__field`)).map(
        (chip) => chip.getBoundingClientRect().right - cardRight,
      );
    }, CARD);

    expect(pastCard).toHaveLength(2);
    for (const past of pastCard) expect(past).toBeLessThanOrEqual(0);
    expect(card).toBeLessThanOrEqual(PHONE.width);
  });

  it('composes at 16px, the size iOS Safari leaves unzoomed', async () => {
    // Bug reported on 2026-12-06: on a phone tapping the message box zoomed the page in
    const composer = await page.evaluate(
      () => getComputedStyle(document.querySelector('#main_dock .input-dock__textarea')!).fontSize,
    );
    expect(composer).toBe('16px');

    const codeEntry = await page.evaluate(
      () => getComputedStyle(document.querySelector('.activity__code-input')!).fontSize,
    );
    expect(codeEntry).toBe('16px');
  });

  it('pans and flicks but never zooms, wherever the finger lands', async () => {
    // Bug reported on 2026-12-06: on a phone the chat could be pinch-zoomed out of its layout
    expect(await page.evaluate(() => getComputedStyle(document.body).touchAction)).toBe('pan-x pan-y');
  });
});
