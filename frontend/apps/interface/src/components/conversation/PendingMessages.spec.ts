// @vitest-environment happy-dom
/**
 * PendingMessages — a lane's waiting rows, feature spec.
 *
 * A lane's waiting rows — the backend's queue (stores/pending.ts): a message
 * sent while the lane was busy, still waiting for it — render at the bottom
 * of that lane as exactly what they will become once it frees: the real user
 * bubble, one per row of the component's OWN lane, with the row's text and
 * attachments; an agent's waiting reply or message folds to its caption as
 * its stored row does. Nothing more: another lane's rows stay out, and a
 * waiting row is never a turn — it carries no turn identity for turnDom to
 * read.
 *
 * Real throughout: PendingMessages, the UserBubble it renders, the real
 * pending store and its real REST read. The only stub is the network
 * boundary — `fetch`, answered with the queue rows the backend would list.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import type { VueWrapper } from '@vue/test-utils';
import { nextTick } from 'vue';
import { createPinia, setActivePinia } from 'pinia';
import { ConfigType } from '@chalie/shared';
import PendingMessages from './PendingMessages.vue';
import { usePendingStore } from '../../stores/pending';
import type { ConversationQueuedMessage } from '../../api/conversation';

let queueRows: ConversationQueuedMessage[] = [];
let mounted: VueWrapper[] = [];

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
}

/** The backend, at the network boundary: the one queue read, answered with
 *  whatever rows the test has installed. */
function fakeBackend(input: RequestInfo | URL): Response {
  const url = new URL(String(input), 'http://chalie.test');
  if (url.pathname === '/api/threads/queue') {
    return json({ success: true, result: { messages: queueRows } });
  }
  return json({ error: `unrouted ${url.pathname}` }, 404);
}

/** One queue row; `over` fills the lane/role/message a test cares about. */
function queued(over: Partial<ConversationQueuedMessage> = {}): ConversationQueuedMessage {
  return {
    thread_id: 0,
    role: 'user',
    message: 'a waiting message',
    attachments: [],
    time: '2026-01-01T00:00:00Z',
    ...over,
  };
}

function track<T extends VueWrapper>(wrapper: T): T {
  mounted.push(wrapper);
  return wrapper;
}

/** Re-read the queue (the real store's real read, off the stubbed boundary)
 *  and open the lane's waiting rows. */
async function openLane(type: string, threadId: number): Promise<VueWrapper> {
  await usePendingStore().refresh(type);
  return track(mount(PendingMessages, { props: { type, threadId } }));
}

beforeEach(() => {
  setActivePinia(createPinia());
  queueRows = [];
  vi.stubGlobal('fetch', fakeBackend);
});

afterEach(() => {
  for (const w of mounted) w.unmount();
  mounted = [];
  vi.unstubAllGlobals();
  document.body.innerHTML = '';
});

describe('a lane\'s waiting rows', () => {
  it('renders one user bubble per user-role row, with the row\'s text and attachments', async () => {
    queueRows = [
      queued({
        message: 'book the museum for saturday',
        attachments: [
          { filename: 'notes.pdf', mime_type: 'application/pdf', is_image: false, url: '/api/files/preview/notes.pdf' },
          { filename: 'chart.png', mime_type: 'image/png', is_image: true, url: '/api/files/preview/chart.png' },
        ],
      }),
      queued({ message: 'and bring the guide' }),
    ];

    const feed = await openLane(ConfigType.USER, 0);

    const bubbles = feed.findAll('.user-message');
    expect(bubbles).toHaveLength(2);
    expect(bubbles[0].find('.user-text').text()).toBe('book the museum for saturday');
    expect(bubbles[1].find('.user-text').text()).toBe('and bring the guide');
    // The row's attachments, as the real bubble's own chips — filename, in order.
    const chips = bubbles[0].findAll('.user-attachments__item');
    expect(chips.map((chip) => chip.find('.user-attachments__name').text())).toEqual(['notes.pdf', 'chart.png']);
    // A row with no attachments shows no attachment list at all.
    expect(bubbles[1].find('.user-attachments').exists()).toBe(false);
    // Nothing added to the bubble: no label, no control, no badge of the
    // component's own.
    expect(feed.find('.user-message__label').exists()).toBe(false);
  });

  it('shows a reply\'s rows in that reply\'s lane, and not in the feed\'s', async () => {
    queueRows = [queued({ thread_id: 7, message: 'a reply waiting into thread 7' })];
    await usePendingStore().refresh(ConfigType.USER);

    const panel = track(mount(PendingMessages, { props: { type: ConfigType.USER, threadId: 7 } }));
    const feed = track(mount(PendingMessages, { props: { type: ConfigType.USER, threadId: 0 } }));

    expect(panel.find('.user-text').text()).toBe('a reply waiting into thread 7');
    expect(feed.findAll('.user-message')).toHaveLength(0);
  });

  it('shows a row once it enters the queue, and takes it back once it leaves', async () => {
    const feed = await openLane(ConfigType.USER, 0);
    expect(feed.findAll('.user-message')).toHaveLength(0);

    queueRows = [queued({ message: 'sent while it was working' })];
    await usePendingStore().refresh(ConfigType.USER);
    await nextTick();

    expect(feed.findAll('.user-message')).toHaveLength(1);
    expect(feed.find('.user-text').text()).toBe('sent while it was working');

    queueRows = [];
    await usePendingStore().refresh(ConfigType.USER);
    await nextTick();

    expect(feed.findAll('.user-message')).toHaveLength(0);
  });
});

describe('an agent\'s waiting rows', () => {
  it('wait in the lane beside the person\'s, oldest first, each folded to its caption until clicked open', async () => {
    queueRows = [
      queued({ message: 'mine, in this lane' }),
      queued({ thread_id: 7, message: 'a reply waiting into thread 7' }),
      queued({
        role: 'delegate:subtask:3',
        message: 'the flights are booked',
        reply_from: { tool_name: 'subtask', summary: 'Book the flights', kind: 'reply' },
      }),
      queued({
        role: 'delegate:subtask:4',
        message: 'halfway through the hotels',
        reply_from: { tool_name: 'subtask', summary: 'Find a hotel', kind: 'message' },
      }),
    ];

    const feed = await openLane(ConfigType.USER, 0);

    const bubbles = feed.findAll('.user-message');
    expect(bubbles.map((b) => b.attributes('data-user-text'))).toEqual([
      'mine, in this lane', 'the flights are booked', 'halfway through the hotels',
    ]);
    // The person's own row carries no caption and is never folded.
    expect(bubbles[0].find('.user-message__label').exists()).toBe(false);
    expect(bubbles[0].classes()).not.toContain('user-message--collapsed');
    // An agent's reply and message read as their stored rows do: folded to
    // the caption naming the subagent, the text hidden until a click opens it.
    const reply = bubbles[1].find('button.user-message__label');
    expect(reply.text()).toBe('Reply from Book the flights agent');
    expect(bubbles[2].find('button.user-message__label').text()).toBe('Message from Find a hotel agent');
    expect(reply.attributes('aria-expanded')).toBe('false');
    const text = bubbles[1].find('.user-text').element as HTMLElement;
    expect(text.style.display).toBe('none');

    await reply.trigger('click');

    expect(reply.attributes('aria-expanded')).toBe('true');
    expect(text.style.display).toBe('');
  });
});

describe('a waiting row is not a turn', () => {
  it('carries no turn identity for turnDom to read', async () => {
    queueRows = [queued({ message: 'still waiting' })];
    const feed = await openLane(ConfigType.USER, 0);

    expect(feed.find('[data-turn-id]').exists()).toBe(false);
    expect(feed.find('[data-type]').exists()).toBe(false);
    expect(feed.find('[data-working]').exists()).toBe(false);
  });
});
