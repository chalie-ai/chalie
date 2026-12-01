// @vitest-environment happy-dom
/**
 * ThreadPanel in delegate mode — feature spec.
 *
 * Clicking a delegate pill opens the panel on that subagent's turn:
 * `session.openDelegatePanel(ref)` sets `panelDelegate`, and the panel reads
 * `GET /api/threads/<id>?channel=<channel>`. The transcript is read-only (no
 * reply box), is captioned as a task from Chalie, may legitimately be empty
 * (the backend keeps a delegate's transcript only for a while), and must never
 * paint a block that came back from some other channel.
 *
 * A typed thread's head carries a menu that archives or renames it: archiving
 * the open thread returns to the list and offers Undo; restoring it keeps it
 * open; renaming edits the title in place; and back returns to the tab the
 * thread is filed under.
 *
 * Real throughout: ThreadPanel, the real TurnView it registers as its surface,
 * the real turnDom surface registry, the real Pinia session store, the real
 * REST wrappers and shared ApiClient, and the real InputDock where the
 * typed-thread contrast needs it. The only fake is the backend itself: `fetch`
 * is the network boundary, answered here with the block each test serves.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import type { VueWrapper } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import ThreadPanel from './ThreadPanel.vue';
import { useSessionStore } from '../../stores/session';
import { upsertDelegateTurn } from '../../utils/turnDom';
import type { ConversationMessage, ConversationTurnBlock, DelegateTurnBlock, ToolCallChip } from '../../api/conversation';

const SEARCH = { channel: 'delegate:web_search', turn_id: 12 };
const AGENT = { channel: 'delegate:code_agent', turn_id: 12 };

/** One `GET /api/threads/<id>` the panel sent: which turn, addressed by what. */
interface Read {
  turnId: number;
  channel: string | null;
  type: string | null;
}

/** Answers a thread read with the block to serve; throwing answers HTTP 500. */
type Serve = (read: Read) => unknown;

const reads: Read[] = [];
let serve: Serve = () => {
  throw new Error('no block served');
};

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
}

/** The configured models the reply dock lists. */
const MODELS = [
  { id: 1, name: 'Opus', model: 'claude-opus-4' },
  { id: 2, name: 'Sonnet', model: 'claude-sonnet-4' },
];
/** Each thread's saved model and level, as the reply dock reads them, by
 *  type and turn id: a turn id is only unique within its type. */
const SETTINGS: Record<string, { provider_id: number; thinking_level: string }> = {
  'user:77': { provider_id: 1, thinking_level: 'high' },
  'user:78': { provider_id: 2, thinking_level: 'medium' },
  'scheduled:77': { provider_id: 2, thinking_level: 'auto' },
};
/** The threads the reply dock read settings for, as `type:turnId`, in order. */
const settingsReads: string[] = [];
/** The threads filed as archived, as `type:turnId`. */
const archivedThreads = new Set<string>();
/** Archive changes the backend took, in order. */
const archives: { thread: string; archived: boolean }[] = [];
/** The names threads were given, by `type:turnId`; a thread read serves its name. */
const names = new Map<string, string>();
/** Renames the backend was sent, in order — refused ones too. */
const renames: { thread: string; name: string }[] = [];

/** The backend, at the network boundary: the thread read, the reply dock's
 *  model listing and thread-settings read, and a thread's archive change with
 *  the archived count read after it, nothing else. */
async function fakeBackend(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
  const url = new URL(String(input), 'http://chalie.test');
  const archive = /^\/api\/threads\/archive\/(\d+)$/.exec(url.pathname);
  if (archive && init?.method === 'POST') {
    const thread = `${url.searchParams.get('type')}:${archive[1]}`;
    const { archived } = JSON.parse(String(init.body)) as { archived: boolean };
    archives.push({ thread, archived });
    if (archived) archivedThreads.add(thread);
    else archivedThreads.delete(thread);
    return json({ success: true, result: { turn_id: Number(archive[1]), archived } });
  }
  const rename = /^\/api\/threads\/rename\/(\d+)$/.exec(url.pathname);
  if (rename && init?.method === 'POST') {
    const thread = `${url.searchParams.get('type')}:${rename[1]}`;
    const { name } = JSON.parse(String(init.body)) as { name: string };
    renames.push({ thread, name });
    if (name.trim().split(/\s+/).length > 10) return json({ error: 'Invalid request body — name: too long' }, 422);
    names.set(thread, name.trim());
    return json({ success: true, result: { turn_id: Number(rename[1]), gist: name.trim() } });
  }
  if (url.pathname === '/api/threads/all') {
    return json({ success: true, result: [], pagination: { page: 1, limit: 1, total: archivedThreads.size } });
  }
  if (url.pathname === '/api/providers/all') {
    return json({ success: true, result: MODELS, pagination: { page: 1, limit: 100, total: MODELS.length } });
  }
  const settings = /^\/api\/threads\/settings\/(-?\d+)$/.exec(url.pathname);
  if (settings) {
    const thread = `${url.searchParams.get('type')}:${settings[1]}`;
    settingsReads.push(thread);
    return json({ success: true, result: { ...(SETTINGS[thread] ?? { provider_id: 1, thinking_level: 'auto' }), turn_id: Number(settings[1]) } });
  }
  const match = /^\/api\/threads\/(\d+)$/.exec(url.pathname);
  if (!match) return json({ error: 'unrouted' }, 404);
  const read: Read = {
    turnId: Number(match[1]),
    channel: url.searchParams.get('channel'),
    type: url.searchParams.get('type'),
  };
  reads.push(read);
  try {
    return json({ success: true, result: await serve(read) });
  } catch {
    return json({ error: 'backend failure' }, 500);
  }
}

function msg(id: string, role: ConversationMessage['role'], content: string, turnId: number): ConversationMessage {
  return { id, role, content, timestamp: '2026-01-01 00:00:00', created_at: '2026-01-01T00:00:00Z', turn_id: turnId };
}

function delegateBlock(ref: { channel: string; turn_id: number }, messages: ConversationMessage[], working = false): DelegateTurnBlock {
  return {
    turn_id: ref.turn_id, gist: null, preview: messages[0]?.content ?? '', last_activity_at: null,
    working, duration_ms: 0, messages, type: null, channel: ref.channel,
  };
}

function userThread(turnId: number, messages: ConversationMessage[]): ConversationTurnBlock {
  return {
    turn_id: turnId, gist: names.get(`user:${turnId}`) ?? 'Museum planning', preview: messages[0]?.content ?? '', last_activity_at: null,
    working: false, duration_ms: 0, messages, type: 'user', archived: archivedThreads.has(`user:${turnId}`),
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const TASK = msg('120', 'user', 'Look up the museum opening hours', 12);
const ANSWER = msg('121', 'assistant', 'The museum opens at nine.', 12);
const REFACTOR = [msg('130', 'user', 'Refactor the config parser', 12), msg('131', 'assistant', 'Refactor finished.', 12)];
const TRIP = [msg('770', 'user', 'Plan the museum trip', 77), msg('771', 'assistant', 'Happy to help plan it.', 77)];

const BACK = 'button[aria-label="Back to threads"]';
const MENU = 'button[aria-label="Thread options"]';

/** Open the head's menu and pick the item labelled `label`. */
async function choose(panel: VueWrapper, label: string): Promise<void> {
  await panel.get(MENU).trigger('click');
  const item = panel.findAll('[role="menuitem"]').find((i) => i.text() === label);
  if (!item) throw new Error(`no "${label}" item in the thread menu`);
  await item.trigger('click');
}

/** The labels of the head menu's items, read from an opened menu. */
async function menuItems(panel: VueWrapper): Promise<string[]> {
  await panel.get(MENU).trigger('click');
  const labels = panel.findAll('[role="menuitem"]').map((i) => i.text());
  await panel.get(MENU).trigger('click');
  return labels;
}

let wrapper: VueWrapper | null = null;

function openPanel(): { panel: VueWrapper; session: ReturnType<typeof useSessionStore> } {
  wrapper = mount(ThreadPanel, { attachTo: document.body });
  return { panel: wrapper, session: useSessionStore() };
}

beforeEach(() => {
  setActivePinia(createPinia());
  reads.length = 0;
  settingsReads.length = 0;
  archivedThreads.clear();
  archives.length = 0;
  names.clear();
  renames.length = 0;
  serve = () => {
    throw new Error('no block served');
  };
  vi.stubGlobal('fetch', fakeBackend);
});

afterEach(() => {
  wrapper?.unmount();
  wrapper = null;
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  document.body.innerHTML = '';
});

describe('opening a delegate transcript', () => {
  it('reads the transcript by its channel, headed by the subagent\'s type, with the task captioned and no reply box', async () => {
    serve = () => delegateBlock(SEARCH, [TASK, ANSWER]);
    const { panel, session } = openPanel();

    session.openDelegatePanel(SEARCH);
    await flushPromises();

    expect(reads).toEqual([{ turnId: 12, channel: 'delegate:web_search', type: null }]);
    expect(panel.find('header').text()).toContain('Web search');
    expect(panel.find('header').text()).not.toMatch(/web_search|\d/);
    expect(panel.text()).toContain('Task from Chalie');
    expect(panel.text()).toContain('Look up the museum opening hours');
    expect(panel.text()).toContain('The museum opens at nine.');
    expect(panel.text()).not.toContain('Transcript expired');
    // Read-only: nothing to type into, and nothing to archive.
    expect(panel.find('textarea').exists()).toBe(false);
    expect(panel.find(MENU).exists()).toBe(false);
    // The task caption belongs to the first user row only, not to Chalie's answer.
    expect(panel.findAll('.msg-row--chalie').some((r) => r.text().includes('Task from Chalie'))).toBe(false);
  });

  it('says "Transcript expired" for an empty block, still names the subagent\'s type, offers no reply box, and fills in when the subagent\'s rows arrive afterwards', async () => {
    serve = () => delegateBlock(SEARCH, []);
    const { panel, session } = openPanel();

    session.openDelegatePanel(SEARCH);
    await flushPromises();

    expect(panel.text()).toContain('Transcript expired');
    expect(panel.find('header').text()).toContain('Web search');
    expect(panel.find('textarea').exists()).toBe(false);
    expect(panel.element.querySelector('[data-turn-id]')).toBeNull();
    // An expiry is a normal outcome, not a load failure.
    expect(session.errorMessage).toBeFalsy();

    // The live path: a delegate frame refetches the turn and upserts it to the
    // surface the panel registered.
    upsertDelegateTurn(delegateBlock(SEARCH, [TASK, ANSWER]));
    await flushPromises();

    expect(panel.text()).not.toContain('Transcript expired');
    expect(panel.text()).toContain('The museum opens at nine.');
  });

  it('refuses to render a block the backend answers on a different channel than the one opened, and reports the load failure instead of an expiry', async () => {
    // The panel warns about the mismatch; that it does is asserted below, the
    // text is not.
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => { /* asserted below */ });
    serve = () => delegateBlock(AGENT, REFACTOR);
    const { panel, session } = openPanel();

    session.openDelegatePanel(SEARCH);
    await flushPromises();

    expect(reads).toEqual([{ turnId: 12, channel: 'delegate:web_search', type: null }]);
    expect(warn).toHaveBeenCalled();
    expect(panel.text()).not.toContain('Refactor');
    expect(panel.element.querySelector('[data-turn-id]')).toBeNull();
    expect(panel.text()).not.toContain('Transcript expired');
    expect(session.errorMessage).toBeTruthy();
    // Nothing left on a loading skeleton either.
    expect(panel.find('[aria-busy="true"]').exists()).toBe(false);
  });

  it('drops the loading skeleton and reports a load failure when the backend fails the read', async () => {
    vi.spyOn(console, 'warn').mockImplementation(() => { /* a failed read is logged; not asserted */ });
    serve = () => {
      throw new Error('backend down');
    };
    const { panel, session } = openPanel();

    session.openDelegatePanel(SEARCH);
    await flushPromises();

    expect(reads).toHaveLength(1);
    expect(session.errorMessage).toBeTruthy();
    // Reported where the user is looking: on the panel, not the dimmed dock under it.
    expect(panel.find('.thread-panel [role="alert"]').text()).toContain(session.errorMessage);
    expect(panel.find('[aria-busy="true"]').exists()).toBe(false);
    expect(panel.element.querySelector('[data-turn-id]')).toBeNull();
    expect(panel.text()).not.toContain('Transcript expired');
  });

  it('shows an error raised while the transcript is open, such as a failed stop, on the panel itself, and dismisses it from there', async () => {
    serve = () => delegateBlock(SEARCH, [TASK, ANSWER]);
    const { panel, session } = openPanel();

    session.openDelegatePanel(SEARCH);
    await flushPromises();
    expect(panel.find('[role="alert"]').exists()).toBe(false);

    session.errorMessage = "Couldn't stop the subagent. Try again.";
    await flushPromises();

    const alert = panel.find('.thread-panel [role="alert"]');
    expect(alert.text()).toContain("Couldn't stop the subagent. Try again.");

    await alert.find('button[aria-label="Dismiss error"]').trigger('click');
    expect(session.errorMessage).toBeNull();
    expect(panel.find('[role="alert"]').exists()).toBe(false);
  });

  it('puts keyboard focus on the back button when it opens, and returns it to the pill that opened it when it closes', async () => {
    serve = () => delegateBlock(SEARCH, [TASK, ANSWER]);
    const pill = document.createElement('button');
    document.body.append(pill);
    pill.focus();
    expect(document.activeElement).toBe(pill);
    const { panel, session } = openPanel();

    session.openDelegatePanel(SEARCH);
    await flushPromises();
    expect(document.activeElement).toBe(panel.find(BACK).element);

    await panel.find(BACK).trigger('click');
    await flushPromises();
    expect(session.panelDelegate).toBeNull();
    expect(document.activeElement).toBe(pill);
  });
});

describe('moving between transcripts', () => {
  it.each([
    ['a transcript with rows', (late: ReturnType<typeof deferred<unknown>>) => late.resolve(delegateBlock(SEARCH, [TASK, ANSWER]))],
    ['an empty transcript', (late: ReturnType<typeof deferred<unknown>>) => late.resolve(delegateBlock(SEARCH, []))],
    ['a failed read', (late: ReturnType<typeof deferred<unknown>>) => late.reject(new Error('backend down'))],
  ])('%s that arrives late for a transcript the person has already left never touches the one they opened next', async (_label, settleLate) => {
    vi.spyOn(console, 'warn').mockImplementation(() => { /* a stale failed read is logged; not asserted */ });
    const slow = deferred<unknown>();
    serve = (read) => (read.channel === SEARCH.channel ? slow.promise : delegateBlock(AGENT, REFACTOR));
    const { panel, session } = openPanel();

    session.openDelegatePanel(SEARCH);
    await flushPromises();
    // Nested click: a second subagent's pill replaces the first.
    session.openDelegatePanel(AGENT);
    await flushPromises();
    expect(panel.find('header').text()).toContain('Coding');
    expect(panel.text()).toContain('Refactor finished.');

    settleLate(slow);
    await flushPromises();

    expect(panel.find('header').text()).toContain('Coding');
    expect(panel.text()).toContain('Refactor finished.');
    expect(panel.text()).not.toContain('The museum opens at nine.');
    expect(panel.text()).not.toContain('Transcript expired');
    expect(session.errorMessage).toBeFalsy();
    expect(panel.element.querySelectorAll('[data-turn-id]')).toHaveLength(1);
  });

  it('another run of the same subagent never leaks into the transcript that is open', async () => {
    serve = () => delegateBlock(SEARCH, [TASK, ANSWER]);
    const { panel, session } = openPanel();
    session.openDelegatePanel(SEARCH);
    await flushPromises();

    // The subagent runs again on the same channel (a new turn id) while the
    // panel is still on the first run.
    upsertDelegateTurn(delegateBlock(
      { channel: SEARCH.channel, turn_id: 13 },
      [msg('140', 'user', 'Look up the gallery hours', 13), msg('141', 'assistant', 'The gallery opens at ten.', 13)],
    ));
    await flushPromises();

    expect(panel.text()).toContain('The museum opens at nine.');
    expect(panel.text()).not.toContain('The gallery opens at ten.');
    expect(panel.element.querySelectorAll('[data-turn-id]')).toHaveLength(1);
  });

  it('a typed thread keeps its reply box and heading; opening a delegate over it drops the reply box and the thread\'s rows, and the back button closes the panel', async () => {
    serve = (read) => (read.channel ? delegateBlock(SEARCH, [TASK, ANSWER]) : userThread(77, TRIP));
    const { panel, session } = openPanel();

    session.openThreadPanel(77, 'user');
    await flushPromises();
    expect(reads).toEqual([{ turnId: 77, channel: null, type: 'user' }]);
    expect(panel.find('textarea').exists()).toBe(true);
    expect(panel.find('header').text()).toContain('Museum planning');
    expect(panel.text()).toContain('Happy to help plan it.');
    expect(panel.text()).not.toContain('Task from Chalie');

    session.openDelegatePanel(SEARCH);
    await flushPromises();
    expect(reads[1]).toEqual({ turnId: 12, channel: 'delegate:web_search', type: null });
    expect(panel.find('textarea').exists()).toBe(false);
    expect(panel.find('header').text()).toContain('Web search');
    expect(panel.text()).toContain('The museum opens at nine.');
    expect(panel.text()).not.toContain('Happy to help plan it.');

    await panel.find(BACK).trigger('click');
    await flushPromises();
    expect(session.panelDelegate).toBeNull();
    expect(session.panelThreadId).toBeNull();
    expect(panel.find('.thread-panel').exists()).toBe(false);
  });

  it('a typed thread shows an error once, above its own reply box, and a delegate opened over it keeps showing it', async () => {
    serve = (read) => (read.channel ? delegateBlock(SEARCH, [TASK, ANSWER]) : userThread(77, TRIP));
    const { panel, session } = openPanel();

    session.openThreadPanel(77, 'user');
    await flushPromises();
    session.errorMessage = 'Provider quota exceeded';
    await flushPromises();
    const alerts = panel.findAll('.thread-panel [role="alert"]');
    expect(alerts).toHaveLength(1);
    expect(alerts[0].text()).toContain('Provider quota exceeded');
    expect(panel.find('footer [role="alert"]').exists()).toBe(true);

    session.openDelegatePanel(SEARCH);
    await flushPromises();
    expect(panel.find('textarea').exists()).toBe(false);
    expect(panel.findAll('.thread-panel [role="alert"]').map((a) => a.text())).toEqual(['Provider quota exceeded']);
  });

  it("a typed thread opened over another shows its own model, level and draft in the reply box", async () => {
    // Browser storage, where a reply box keeps its draft: the test runtime's
    // own has no backing file, so an in-memory one stands in.
    const saved = new Map<string, string>();
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => saved.get(key) ?? null,
      setItem: (key: string, value: string) => void saved.set(key, value),
    });
    const PARIS = [msg('780', 'user', 'Book the Paris hotel', 78), msg('781', 'assistant', 'Which dates?', 78)];
    serve = (read) => (read.turnId === 78 ? userThread(78, PARIS) : userThread(77, TRIP));
    const { panel, session } = openPanel();

    session.openThreadPanel(77, 'user');
    await flushPromises();
    expect(panel.get('#modelLabel').text()).toBe('claude-opus-4 · High');
    await panel.get('textarea').setValue('Saturday works');

    session.openThreadPanel(78, 'user');
    await flushPromises();
    expect(settingsReads).toEqual(['user:77', 'user:78']);
    expect(panel.get('#modelLabel').text()).toBe('claude-sonnet-4 · Medium');
    expect((panel.get('textarea').element as HTMLTextAreaElement).value).toBe('');

    session.openThreadPanel(77, 'user');
    await flushPromises();
    expect(panel.get('#modelLabel').text()).toBe('claude-opus-4 · High');
    expect((panel.get('textarea').element as HTMLTextAreaElement).value).toBe('Saturday works');
    expect(session.errorMessage).toBeFalsy();
  });

  it('a thread of another type that shares the open thread\'s number shows its own model and level', async () => {
    serve = () => userThread(77, TRIP);
    const { panel, session } = openPanel();

    session.openThreadPanel(77, 'user');
    await flushPromises();
    expect(panel.get('#modelLabel').text()).toBe('claude-opus-4 · High');

    session.openThreadPanel(77, 'scheduled');
    await flushPromises();
    expect(settingsReads).toEqual(['user:77', 'scheduled:77']);
    expect(panel.get('#modelLabel').text()).toBe('claude-sonnet-4 · Auto');
    expect(session.errorMessage).toBeFalsy();
  });
});

describe("archiving from a thread's head", () => {
  const toastText = (): string | null => document.querySelector('.chalie-toast span')?.textContent ?? null;
  const undoButton = (): HTMLButtonElement | null => document.querySelector<HTMLButtonElement>('.chalie-toast__undo');

  it('archiving the open thread files it, returns to the active list and offers Undo, which restores it', async () => {
    serve = () => userThread(77, TRIP);
    const { panel, session } = openPanel();
    session.openThreadPanel(77, 'user');
    await flushPromises();
    expect(await menuItems(panel)).toEqual(['Archive', 'Rename']);

    await choose(panel, 'Archive');
    await flushPromises();

    expect(archives).toEqual([{ thread: 'user:77', archived: true }]);
    expect(session.panelThreadId).toBeNull();
    expect(panel.find('.thread-panel').exists()).toBe(false);
    expect(session.listArchived).toBe(false);
    expect(session.archivedCount).toBe(1);
    expect(toastText()).toBe('Thread archived.');

    undoButton()?.click();
    await flushPromises();
    expect(archives).toEqual([{ thread: 'user:77', archived: true }, { thread: 'user:77', archived: false }]);
    expect(session.archivedCount).toBe(0);
    expect(session.errorMessage).toBeFalsy();
  });

  it('an archived thread opened from the Archived tab offers Restore, stays open once restored, and archiving it again returns to the active list', async () => {
    archivedThreads.add('user:77');
    serve = () => userThread(77, TRIP);
    const { panel, session } = openPanel();
    session.showList(true);
    session.openThreadPanel(77, 'user');
    await flushPromises();
    expect(await menuItems(panel)).toEqual(['Restore', 'Rename']);

    await choose(panel, 'Restore');
    await flushPromises();

    expect(archives).toEqual([{ thread: 'user:77', archived: false }]);
    expect(session.panelThreadId).toBe(77);
    expect(panel.text()).toContain('Happy to help plan it.');
    expect(await menuItems(panel)).toEqual(['Archive', 'Rename']);
    expect(toastText()).toBe('Restored to your threads.');
    expect(undoButton()).toBeNull();

    await choose(panel, 'Archive');
    await flushPromises();
    expect(archives.at(-1)).toEqual({ thread: 'user:77', archived: true });
    expect(session.panelThreadId).toBeNull();
    expect(session.listArchived).toBe(false);
  });

  it('back returns to the tab the open thread is filed under, and a subagent transcript leaves the tab as it was', async () => {
    archivedThreads.add('user:78');
    serve = (read) => (read.channel ? delegateBlock(SEARCH, [TASK, ANSWER]) : userThread(read.turnId, TRIP));
    const { panel, session } = openPanel();

    session.openThreadPanel(78, 'user');
    await flushPromises();
    await panel.get(BACK).trigger('click');
    await flushPromises();
    expect(session.listArchived).toBe(true);

    session.openThreadPanel(77, 'user');
    await flushPromises();
    await panel.get(BACK).trigger('click');
    await flushPromises();
    expect(session.listArchived).toBe(false);

    session.showList(true);
    session.openDelegatePanel(SEARCH);
    await flushPromises();
    await panel.get(BACK).trigger('click');
    await flushPromises();
    expect(session.listArchived).toBe(true);
  });
});

describe("renaming from a thread's head", () => {
  const field = (panel: VueWrapper) => panel.find<HTMLInputElement>('input[aria-label="Thread name"]');
  const title = (panel: VueWrapper) => panel.get('.thread-panel__header .thread-panel__title').text();

  it('Rename turns the title into a field holding its name; Enter keeps the new name once and the title shows it', async () => {
    serve = () => userThread(77, TRIP);
    const { panel, session } = openPanel();
    session.openThreadPanel(77, 'user');
    await flushPromises();
    expect(title(panel)).toBe('Museum planning');

    await choose(panel, 'Rename');
    await flushPromises();
    expect(field(panel).element.value).toBe('Museum planning');
    expect(document.activeElement).toBe(field(panel).element);
    expect(panel.find('[role="menu"]').exists()).toBe(false);

    await field(panel).setValue('  Museum trip, Saturday  ');
    await field(panel).trigger('keydown', { key: 'Enter' });
    await field(panel).trigger('blur'); // Enter, then the field loses focus: one save
    await flushPromises();

    expect(renames).toEqual([{ thread: 'user:77', name: 'Museum trip, Saturday' }]);
    expect(field(panel).exists()).toBe(false);
    expect(title(panel)).toBe('Museum trip, Saturday');
    expect(session.errorMessage).toBeFalsy();
  });

  it('a name the server refuses stays in the field with the reason shown, and a shorter one then saves', async () => {
    serve = () => userThread(77, TRIP);
    const { panel, session } = openPanel();
    session.openThreadPanel(77, 'user');
    await flushPromises();
    const tooLong = 'One two three four five six seven eight nine ten eleven';

    await choose(panel, 'Rename');
    await flushPromises();
    await field(panel).setValue(tooLong);
    await field(panel).trigger('keydown', { key: 'Enter' });
    await flushPromises();

    expect(renames).toEqual([{ thread: 'user:77', name: tooLong }]);
    expect(field(panel).element.value).toBe(tooLong);
    expect(session.errorMessage).toBe('That name is too long. Try a shorter one.');
    expect(panel.text()).toContain('That name is too long. Try a shorter one.');

    await field(panel).setValue('One two three');
    await field(panel).trigger('keydown', { key: 'Enter' });
    await flushPromises();

    expect(title(panel)).toBe('One two three');
    expect(session.errorMessage).toBeFalsy();
  });

  it('Escape gives up the edit and leaves the thread open; an emptied or unchanged name sends nothing', async () => {
    serve = () => userThread(77, TRIP);
    const { panel, session } = openPanel();
    session.openThreadPanel(77, 'user');
    await flushPromises();

    await choose(panel, 'Rename');
    await flushPromises();
    await field(panel).setValue('Something else');
    await field(panel).trigger('keydown', { key: 'Escape' });
    await flushPromises();
    expect(field(panel).exists()).toBe(false);
    expect(session.panelThreadId).toBe(77);
    expect(title(panel)).toBe('Museum planning');

    await choose(panel, 'Rename');
    await flushPromises();
    await field(panel).setValue('   ');
    await field(panel).trigger('blur');
    await flushPromises();
    expect(field(panel).exists()).toBe(false);

    await choose(panel, 'Rename');
    await flushPromises();
    await field(panel).trigger('keydown', { key: 'Enter' });
    await flushPromises();

    expect(renames).toEqual([]);
    expect(title(panel)).toBe('Museum planning');
  });
});

describe('a scheduled run, as the server sends it', () => {
  /** A stored row with every field the server's message shape carries; the
   *  ones a row does not use arrive as `null`, never absent. */
  function stored(id: string, role: ConversationMessage['role'], content: string, rest: Partial<ConversationMessage>): ConversationMessage {
    return {
      ...msg(id, role, content, 5), attachments: null, tool_calls: null, segments: null,
      settled: null, joined: null, speaker: null, voice_state: null, thinking: null, plan: null, ...rest,
    };
  }

  function call(id: number, tool_name: string, params: Record<string, unknown>): ToolCallChip {
    return { id, tool_name, params, summary: '', state: 'done', ended_at: '2026-01-01T00:00:01Z', delegate: null };
  }

  const PROMPT = stored('50', 'user', 'Check the backups', {
    joined: false, tool_calls: [call(1, 'recall', { query: 'Check the backups', _auto: true })],
  });
  const STEP = stored('51', 'assistant', '', { segments: [], settled: false, tool_calls: [call(2, 'read', { source: '/backups/log.txt' })] });
  // The reply made no calls of its own, so the server sends `tool_calls: null`.
  const REPLY = stored('52', 'assistant', 'All backups finished.', {
    settled: true, segments: [{ type: 'text', content: 'All backups finished.', tag: null, synthesis: null, payload: null, created_at: null }],
  });

  it('opens with its prompt, the calls its step made and its reply, and reports no load failure', async () => {
    serve = () => ({ ...userThread(5, [PROMPT, STEP, REPLY]), gist: 'Backup check', type: 'scheduled', channel: null });
    const { panel, session } = openPanel();

    session.openThreadPanel(5, 'scheduled');
    await flushPromises();

    expect(reads).toEqual([{ turnId: 5, channel: null, type: 'scheduled' }]);
    expect(session.errorMessage).toBeFalsy();
    expect(panel.find('header').text()).toContain('Backup check');
    expect(panel.text()).toContain('Check the backups');
    expect(panel.text()).toContain('All backups finished.');
    expect(panel.text()).toContain('Read 1 file');
    expect(panel.element.querySelectorAll('.turn-view')).toHaveLength(1);
  });
});
