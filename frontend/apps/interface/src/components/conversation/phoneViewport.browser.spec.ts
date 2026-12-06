/**
 * THE PHONE VIEWPORT — feature spec, in a real browser.
 *
 * A phone gives the chat 390px and nothing more: the page refuses horizontal
 * scroll (html/body `overflow-x: hidden` in interface.scss) and refuses zoom
 * (`touch-action`, and the WebKit gestures main.ts cancels), so every reply,
 * card and control has to fit the width it is given. What fits is a layout
 * question, and a layout question can only be answered where layout happens —
 * happy-dom resolves no box for anything — so this bundles the app and asks
 * Chrome where the edges land at 390×844.
 *
 * Real throughout: ChalieBubble under its own global `.chalie-markup` rules,
 * ImagePreviewCard, ContactsCard, the shared code-entry field, the InputDock
 * composer, the app's own stylesheets — bundled by vite with the app's own
 * config and run in Chrome. The fakes are the backend and the two wide images,
 * answered at the network; every other host is refused. The mount is a
 * `.conversation-spine`, the gutters and measure the phone actually gives it.
 *
 * Each test names the one thing that must not stick out; revert the fix it
 * covers and that test goes red.
 */
import { afterAll, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';
import { chromium } from '@playwright/test';
import type { Browser, Page, Route } from '@playwright/test';

const ROOT = fileURLToPath(new URL('../../../', import.meta.url));
const ORIGIN = 'http://chalie.test';
const ENTRY = 'virtual:phone-viewport-page';

/** iPhone 14: the width nothing may exceed, and the height it scrolls within. */
const PHONE = { width: 390, height: 844 };

/** A URL 200 characters long with no break opportunity anywhere in it. */
const LONG_URL = `https://chalie.example/${'unbreakablepathsegment'.repeat(12)}`.slice(0, 200);

/** An e-mail address exactly 120 characters, breakable at nothing but its '@'. */
const LONG_EMAIL = `adeleling${'branchofficenotifications'.repeat(3)}branchofficenotificat@chalie.example`;

/** A number as unbreakable, so the chip beside it has to give too. */
const LONG_PHONE = `+447700900${'1'.repeat(30)}`;

/** A cell whose every word is one unbreakable run of 80 characters. */
const WIDE_CELL = 'unbreakabletablecell'.repeat(4);

/**
 * A table the column cannot hold: 24 of them, each a long cell.
 *
 * Six columns of long words would prove nothing — a table with a definite width
 * is squeezed to the column it is given, and a long word in it is already
 * re-broken by `.speech-form__text { word-break: break-word }`. So such a table
 * ends at the bubble with or without the fix, in Chrome. What the column
 * genuinely cannot hold is a table whose *columns*, each carrying its own cell
 * padding, together outgrow it: a spreadsheet-shaped reply. That is the case
 * the table's own sideways scroll exists for, and the one that runs off a 390px
 * screen when the table is left as a plain 100%-wide box.
 */
const WIDE_COLUMNS = 24;

/**
 * The reply, wide in every way a reply can be wide: that table, an `<img>`
 * 1200px across, and a URL that will not break. It arrives through renderMarkup
 * as any reply does.
 */
const row = (tag: string) =>
  `<tr>${Array.from({ length: WIDE_COLUMNS }, (_, column) => `<${tag}>${WIDE_CELL}${column}</${tag}>`).join('')}</tr>`;

const WIDE_REPLY = [
  '<p>A reply wider than the screen it arrived on.</p>',
  `<table><thead>${row('th')}</thead><tbody>${row('td')}</tbody></table>`,
  `<img src="${ORIGIN}/panorama-1200.svg" alt="A panorama 1200 pixels wide">`,
  `<p>${LONG_URL}</p>`,
].join('\n');

/**
 * Both fixtures draw 1200 units across, so an unconstrained image asks for
 * 1200px of layout. The reply's carries an intrinsic 1200×800; the card's
 * declares no size at all, which is the case ImagePreviewCard documents — a
 * bitmap that "reports 0×0", where the card's own CSS is what sizes the image
 * rather than the component's ratio-derived inline width. That CSS is the
 * subject here.
 *
 * renderMarkup only ever serves an image `src` over http(s), so both come from
 * the network rather than inline as a data URL.
 */
const PANORAMA_1200 =
  '<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="800" viewBox="0 0 1200 800">' +
  '<rect width="1200" height="800" fill="#7A2430"/></svg>';
const PREVIEW_1200 =
  '<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0" viewBox="0 0 1200 800">' +
  '<rect width="1200" height="800" fill="#1F4A86"/></svg>';

/** One reply, one card image, one contact, one shared field, one composer. */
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
  turn_id: 5,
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
  '.css': 'text/css',
  '.woff2': 'font/woff2',
};

let files: Map<string, { type: string; body: string | Uint8Array }>;
let browser: Browser;
let page: Page;

/** Bundle the page in memory, keyed by the path the browser asks for. */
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
  // In build mode, never watch mode, vite answers with the bundle itself.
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

/** The page's own files, the two images, and a dock with one model to name. */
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
  if (url.pathname === '/api/providers/all') {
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
      body: JSON.stringify({ success: true, result: { turn_id: -1, provider_id: 1, thinking_level: 'auto' } }),
    });
  }
  return route.abort();
}

const BUBBLE = '.speech-form--chalie';
const MARKUP = `${BUBBLE} .chalie-markup`;
const TABLE = `${MARKUP} .chalie-table`;
const CARD = '.rich-card.ct';

/** Right edge of an element as painted; `within` scopes it to its container. */
function right(selector: string, within?: string): Promise<number> {
  return page.evaluate(
    (path) => (document.querySelector(path) as Element).getBoundingClientRect().right,
    within ? `${within} ${selector}` : selector,
  );
}

/** How far an element's own content reaches past the box it is given. */
function overflowX(selector: string): Promise<{ box: number; content: number }> {
  return page.evaluate((path) => {
    const element = document.querySelector(path) as HTMLElement;
    return { box: element.clientWidth, content: element.scrollWidth };
  }, selector);
}

/** The page's content width, as the element that actually carries the overflow. */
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
  // useMarkup lazy-loads a reply's images (its `_wireImage`), so the wide one below
  // the fold is fetched only once a reader scrolls the reply to it, as a phone
  // does — and it has to have loaded, because its own 1200px is what the CSS is
  // then asked to contain.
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
    const bubble = await right(BUBBLE);
    const table = await right('.chalie-table', MARKUP);
    const image = await right('img', MARKUP);
    const page_ = await contentWidth();

    // Nothing on the page may widen it: the page is scrolled by dragging, never
    // sideways, so an element reaching past the phone is an element cut off.
    // body is the scroll container that carries the overflow, and the document
    // with it — both are read, so nothing wide hides below the fold either.
    expect(page_.body).toBeLessThanOrEqual(PHONE.width);
    expect(page_.document).toBeLessThanOrEqual(PHONE.width);

    // Too many columns for the column: the table's box still ends at the bubble,
    // and the table scrolls sideways inside it instead of pushing the reply — and
    // the page — wider.
    expect(table).toBeLessThanOrEqual(bubble);
    const scroll = await overflowX(TABLE);
    expect(scroll.content).toBeGreaterThan(scroll.box);

    // An image gives to the column's width rather than keeping its own.
    expect(image).toBeLessThanOrEqual(bubble);
  });

  it('keeps a card image inside the card that frames it', async () => {
    const card = await right('.image-preview-card');
    const image = await right('.image-preview-card__img', '.image-preview-card');

    // The card used to size the image off the window (90vw), which is wider than
    // the card once the card sits inside its own padding.
    expect(image).toBeLessThanOrEqual(card);
  });

  it('keeps a 120-character e-mail and a long number inside the contact card', async () => {
    const card = await right(CARD);
    const pastCard = await page.evaluate((selector) => {
      const cardRight = document.querySelector(selector)!.getBoundingClientRect().right;
      return Array.from(document.querySelectorAll(`${selector} .ct__field`)).map(
        (chip) => chip.getBoundingClientRect().right - cardRight,
      );
    }, CARD);

    // A chip is a flex item: without a floor under its width it pushes past the
    // card rather than shrink, and without a wrap its e-mail runs out of it.
    expect(pastCard).toHaveLength(2);
    for (const past of pastCard) expect(past).toBeLessThanOrEqual(0);
    expect(card).toBeLessThanOrEqual(PHONE.width);
  });

  it('composes at 16px, the size iOS Safari leaves unzoomed', async () => {
    const composer = await page.evaluate(
      () => getComputedStyle(document.querySelector('#main_dock .input-dock__textarea')!).fontSize,
    );
    expect(composer).toBe('16px');

    // Including a field whose own type outranks a plain element selector: the
    // shared code entry sets 12px on two classes (.activity__code
    // .activity__code-input in packages/shared/src/ui/AskCodeEntry.vue), and a
    // focused 12px field zooms the page just the same.
    const codeEntry = await page.evaluate(
      () => getComputedStyle(document.querySelector('.activity__code-input')!).fontSize,
    );
    expect(codeEntry).toBe('16px');
  });

  it('pans and flicks but never zooms, wherever the finger lands', async () => {
    // Fitting the screen makes pinch and double-tap zoom unnecessary. The gesture
    // events main.ts cancels are iOS Safari's own and only run in the app; the
    // stylesheet's rule is what covers every surface, and every finger.
    expect(await page.evaluate(() => getComputedStyle(document.body).touchAction)).toBe('pan-x pan-y');
  });
});
