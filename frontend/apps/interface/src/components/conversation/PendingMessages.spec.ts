// @vitest-environment happy-dom
/**
 * PendingMessages — a lane's waiting rows, feature spec.
 *
 * A lane's waiting rows — the backend's queue (stores/pending.ts): a message
 * sent while the lane was busy, still waiting for it — render at the bottom of
 * that lane as what they will become once it frees: the real user bubble, one
 * per row of the component's OWN lane, with the row's text and attachments; an
 * agent's waiting reply or message folds to its caption as its stored row does.
 * While they wait they say so: every queued bubble carries the class that dims
 * it (`.user-message--queued`, opacity .8), and the person's own row offers an
 * Edit control under the bubble — an agent's row is dimmed the same way but is
 * not the person's to rewrite. Edit opens the bubble into a textarea holding its
 * text: Save or Enter sends the new text to the lane it waits on (POST
 * /api/threads/edit/<thread_id>) and refetches the pending list, Escape or
 * Cancel drops the edit without touching the row, Shift+Enter breaks a line
 * instead of saving, and Save waits while the text is blank. A message the lane
 * has already taken refuses the edit — the surface toasts that it already
 * started and shows the lane as it now is. A waiting row is never a turn: it
 * carries no turn identity for turnDom to read.
 *
 * Real throughout: PendingMessages, the UserBubble it renders, the real pending
 * store and its real REST read, the real toast. The only stub is the network
 * boundary — `fetch`, answered with the queue rows the backend would list and
 * the edit answer it would give.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import type { VueWrapper } from '@vue/test-utils';
import { nextTick } from 'vue';
import { createPinia, setActivePinia } from 'pinia';
import { ConfigType } from '@chalie/shared';
import PendingMessages from './PendingMessages.vue';
import { usePendingStore } from '../../stores/pending';
import type { ConversationQueuedMessage } from '../../api/conversation';

let queueRows: ConversationQueuedMessage[] = [];
let mounted: VueWrapper[] = [];

/** What the backend answers once the lane has taken the message mid-edit. */
const STARTED = 'That message has already started, so it can\'t be edited.';
/** What the surface says about it, in the toast. */
const STARTED_TOAST = 'It already started, so it can\'t be edited';

/** Every edit the component has asked for, in order. */
let edits: { pathname: string; type: string | null; body: unknown }[] = [];
/** True while the backend refuses the edit: the lane took the message. */
let laneTookIt = false;

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
}

/** The backend, at the network boundary: the queue read answered with whatever
 *  rows the test has installed, and the edit answered the way the lane would —
 *  the same row, waiting with the new text, or the 409 once it has been taken. */
function fakeBackend(input: RequestInfo | URL, init?: RequestInit): Response {
  const url = new URL(String(input), 'http://chalie.test');
  if (url.pathname === '/api/threads/queue') {
    return json({ success: true, result: { messages: queueRows } });
  }
  if (url.pathname.startsWith('/api/threads/edit/')) {
    const body = JSON.parse(String(init?.body)) as { message: string };
    edits.push({ pathname: url.pathname, type: url.searchParams.get('type'), body });
    if (laneTookIt) return json({ error: STARTED }, 409);
    queueRows = queueRows.map((row) => ({ ...row, message: body.message }));
    return json({
      success: true,
      result: { turn_id: Number(url.pathname.split('/').pop()), message: body.message },
    });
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

/** An agent's waiting reply, as the queue lists it. */
function agentReply(over: Partial<ConversationQueuedMessage> = {}): ConversationQueuedMessage {
  return queued({
    role: 'delegate:subtask:3',
    message: 'the flights are booked',
    reply_from: { tool_name: 'subtask', summary: 'Book the flights', kind: 'reply' },
    ...over,
  });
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

/** Open a waiting row for editing, returning its textarea. */
async function editOf(feed: VueWrapper, row = 0) {
  await feed.findAll('.pending-message__edit')[row].trigger('click');
  return feed.get('textarea.pending-message-editor__text');
}

beforeEach(() => {
  setActivePinia(createPinia());
  queueRows = [];
  edits = [];
  laneTookIt = false;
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
    // Nothing labels or badges a waiting row: it reads as the bubble it will
    // become, dimmed, with one control under the person's own.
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
      agentReply(),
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

  it('is dimmed like the person\'s, but is not the person\'s to edit', async () => {
    queueRows = [queued({ message: 'mine, in this lane' }), agentReply()];

    const feed = await openLane(ConfigType.USER, 0);

    // Dimmed the same way — it waits too.
    expect(feed.findAll('.user-message.user-message--queued')).toHaveLength(2);
    // And it carries no Edit: only the person's own waiting message is theirs
    // to rewrite.
    const rows = feed.findAll('.pending-message-row');
    expect(rows[0].find('.pending-message__edit').exists()).toBe(true);
    expect(rows[1].find('.pending-message__edit').exists()).toBe(false);
  });
});

describe('a waiting message reads as one', () => {
  it('dims every queued bubble, the person\'s and the agent\'s alike', async () => {
    queueRows = [queued({ message: 'still waiting' }), agentReply()];

    const feed = await openLane(ConfigType.USER, 0);

    // One class carries the dimming, and it sits on every queued bubble, on the
    // bubble element itself.
    const dimmed = feed.findAll('.user-message--queued');
    expect(dimmed).toHaveLength(2);
    expect(dimmed.map((bubble) => bubble.classes()).every((c) => c.includes('user-message'))).toBe(true);
    // The rule itself (`.user-message--queued { opacity: .8 }`) lives in the
    // component's scoped style, which this DOM environment never applies —
    // only the browser specs read computed styles. Here the one class doing the
    // dimming, on the bubble element itself, is what the spec can hold.
    // A sent message renders elsewhere (TurnView) without the class; nothing
    // here is a turn.
    expect(feed.find('.user-message:not(.user-message--queued)').exists()).toBe(false);
  });

  it('offers an Edit control under the person\'s own row, saying what it is', async () => {
    queueRows = [queued({ message: 'still waiting' })];

    const feed = await openLane(ConfigType.USER, 0);

    const edit = feed.get('.pending-message__edit');
    expect(edit.text()).toBe('Edit');
    expect(edit.attributes('aria-label')).toBe('Edit the waiting message');
    // Under the bubble, in the same row: the bubble first, the control after it.
    const row = feed.get('.pending-message-row');
    expect(row.element.children[0].classList.contains('user-message')).toBe(true);
    expect(row.element.children[1].classList.contains('pending-message__edit')).toBe(true);
  });
});

describe('editing a waiting message', () => {
  it('opens the bubble into a textarea holding the waiting text', async () => {
    queueRows = [queued({ message: 'book the aisle seat' })];
    const feed = await openLane(ConfigType.USER, 0);

    const editor = await editOf(feed);

    expect((editor.element as HTMLTextAreaElement).value).toBe('book the aisle seat');
    // The bubble it replaces is off screen until the edit is kept or given up.
    expect(feed.findAll('.user-message')).toHaveLength(0);
    // Save is ready at once — the textarea holds the row's own text, which is
    // not blank; only an edit emptied out has to wait.
    expect(feed.get('.pending-message-editor__save').text()).toBe('Save');
    expect(feed.get('.pending-message-editor__save').attributes('disabled')).toBeUndefined();
    expect(feed.get('.pending-message-editor__cancel').text()).toBe('Cancel');
  });

  it('sends the new text to the lane it waits on, and the row still waits dimmed with it', async () => {
    queueRows = [queued({ thread_id: 7, message: 'book the aisle seat' })];
    const panel = await openLane(ConfigType.USER, 7);

    const editor = await editOf(panel);
    await editor.setValue('book the window seat instead');
    await panel.get('.pending-message-editor__save').trigger('click');
    await flushPromises();

    expect(edits).toEqual([{
      pathname: '/api/threads/edit/7',
      type: ConfigType.USER,
      body: { message: 'book the window seat instead' },
    }]);
    // The editor is gone, and the lane's row — refetched, still waiting — now
    // says the new text.
    expect(panel.find('.pending-message-editor').exists()).toBe(false);
    expect(panel.find('.user-text').text()).toBe('book the window seat instead');
    expect(panel.findAll('.user-message--queued')).toHaveLength(1);
  });

  it('Enter keeps the edit; Shift+Enter only breaks a line', async () => {
    queueRows = [queued({ message: 'book the aisle seat' })];
    const feed = await openLane(ConfigType.USER, 0);

    const editor = await editOf(feed);
    await editor.setValue('book the window seat\nand the view');
    await editor.trigger('keydown', { key: 'Enter', shiftKey: true });
    await flushPromises();
    expect(edits).toHaveLength(0);
    expect(feed.find('.pending-message-editor').exists()).toBe(true);

    await editor.trigger('keydown', { key: 'Enter' });
    await flushPromises();

    expect(edits.map((edit) => edit.body)).toEqual([{ message: 'book the window seat\nand the view' }]);
    expect(feed.find('.pending-message-editor').exists()).toBe(false);
  });

  it('Escape drops the edit and leaves the waiting row exactly as it was', async () => {
    queueRows = [queued({ message: 'book the aisle seat' })];
    const feed = await openLane(ConfigType.USER, 0);

    const editor = await editOf(feed);
    await editor.setValue('a different thing entirely');
    await editor.trigger('keydown', { key: 'Escape' });
    await nextTick();

    expect(edits).toHaveLength(0);
    expect(feed.find('.pending-message-editor').exists()).toBe(false);
    expect(feed.find('.user-text').text()).toBe('book the aisle seat');
    expect(feed.find('.user-message--queued').exists()).toBe(true);
  });

  it('Save waits while the text is blank, and an Enter with nothing in it sends nothing', async () => {
    queueRows = [queued({ message: 'book the aisle seat' })];
    const feed = await openLane(ConfigType.USER, 0);

    const editor = await editOf(feed);
    await editor.setValue('   ');
    expect(feed.get('.pending-message-editor__save').attributes('disabled')).toBeDefined();
    await editor.trigger('keydown', { key: 'Enter' });
    await flushPromises();
    expect(edits).toHaveLength(0);

    await editor.setValue('kept');
    expect(feed.get('.pending-message-editor__save').attributes('disabled')).toBeUndefined();
    await editor.trigger('keydown', { key: 'Enter' });
    await flushPromises();
    expect(edits.map((edit) => edit.body)).toEqual([{ message: 'kept' }]);
  });

  it('a message the lane already took toasts why, and the lane shows what it holds now', async () => {
    queueRows = [queued({ message: 'book the aisle seat' })];
    const feed = await openLane(ConfigType.USER, 0);

    const editor = await editOf(feed);
    // The turn opened with the message while the person was rewriting it, and
    // the queue has moved on.
    laneTookIt = true;
    queueRows = [];
    await editor.setValue('book the window seat instead');
    await feed.get('.pending-message-editor__save').trigger('click');
    await flushPromises();

    expect(document.querySelector('.chalie-toast')?.textContent).toBe(STARTED_TOAST);
    // The editor is dropped and the lane refetched: its row is no longer there.
    expect(feed.find('.pending-message-editor').exists()).toBe(false);
    expect(feed.findAll('.user-message')).toHaveLength(0);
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
