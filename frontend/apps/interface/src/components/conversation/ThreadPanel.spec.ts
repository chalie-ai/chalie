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
 * A subagent's transcript is an OVERLAY pop-out, not a replacement: it opens on
 * top of whatever is open — the thread that spawned it stays rendered (and
 * readable, and replyable) underneath, or the home list when it was opened from
 * the Activity drawer. Its header carries no way back to the list; in that place
 * is the thread that launched it, as a button, and its Stop while it runs (the
 * only stop it has: its live line carries none), and a close that leaves what is
 * underneath exactly as it was. Escape stops at the pop-out.
 *
 * A typed thread's head carries a menu that archives or renames it, and files it
 * under one of the person's projects: archiving the open thread returns to the
 * list and offers Undo; a thread still working cannot be archived, so that item
 * is disabled; an archived thread is offered Restore only — no Rename, and no
 * reply dock under it, just the note saying to restore it; restoring keeps it
 * open; renaming edits the title in place; and back returns to the tab the
 * thread is filed under. A filed thread wears its project as a label before the
 * title, in that project's colour; the menu's Project view chooses the label,
 * takes the thread out of one, or makes a new project with a colour.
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
import { useAgentsStore } from '../../stores/agents';
import type { Agent } from '../../api/agents';
import { setTurnWorking, upsertDelegateTurn } from '../../utils/turnDom';
import type {
  ConversationMessage,
  ConversationThread,
  ConversationTurnBlock,
  DelegateTurnBlock,
  ToolCallChip,
} from '../../api/conversation';
import type { Project } from '../../api/projects';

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
/** The person's projects, in the order the backend lists them; the store is
 *  what sorts them A–Z for the menu. */
const projects: Project[] = [];
/** The project each thread is filed under, as `type:turnId`; a thread missing
 *  from it is Uncategorised. */
const projectOf = new Map<string, number>();
/** Project moves the backend was sent, in order. */
const projectMoves: { thread: string; projectId: number | null }[] = [];
/** The turn ids each project holds, newest first as the backend lists them —
 *  what the project chip's menu pages through, and what a group read answers. */
const threadsOfProject = new Map<number, number[]>();
/** Each `GET /api/threads/all` the page sent: which page of which group. */
const listReads: { limit: number; page: number; archived: string | null; project: string | null }[] = [];
/** Stops the backend was sent, as `<path>?<query>`, in order. */
const stops: string[] = [];
/** How the backend answers a stop. */
const STOPPED = { success: true, result: { cancelled: true, reason: null } };

/** The backend, at the network boundary: the thread read, the reply dock's
 *  model listing and thread-settings read, a thread's archive change with the
 *  archived count read after it, its rename, its move under (or out of) a
 *  project, and the project listing a menu opens with — plus the create that a
 *  new-project form posts, with the 409 a taken name gets. Nothing else. */
async function fakeBackend(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
  const url = new URL(String(input), 'http://chalie.test');
  // A stop: recorded with the address it was aimed at, and answered with the ack.
  if (init?.method === 'DELETE') {
    stops.push(url.pathname + url.search);
    return json(STOPPED);
  }
  // Opening a thread marks it read on the server (the feed's unread flag); the
  // ack is all it answers, and it is not a read, so nothing is recorded.
  const markRead = /^\/api\/threads\/read\/(\d+)$/.exec(url.pathname);
  if (markRead && init?.method === 'POST') {
    return json({ success: true, result: { turn_id: Number(markRead[1]), unread: false } });
  }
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
    const limit = Number(url.searchParams.get('limit'));
    const page = Number(url.searchParams.get('page'));
    const archived = url.searchParams.get('archived');
    const project = url.searchParams.get('project');
    listReads.push({ limit, page, archived, project });
    // A group read names the project it is the group of; the Archived tab's
    // count read names none and is answered with just its total.
    const ids = project == null ? [] : threadsOfProject.get(Number(project)) ?? [];
    const matching = ids.filter(
      (turnId) => archived === null || archived === (archivedThreads.has(`user:${turnId}`) ? '1' : '0'),
    );
    return json({
      success: true,
      result: matching.slice((page - 1) * limit, page * limit).map(threadRow),
      pagination: { page, limit, total: project == null ? archivedThreads.size : matching.length },
    });
  }
  if (url.pathname === '/api/projects/all') {
    return json({ success: true, result: projects, pagination: { page: 1, limit: 100, total: projects.length } });
  }
  // `-1` is the backend's "no row yet" id. A name another project already holds
  // — compared case-insensitively — is the 409 the new-project form shows.
  if (url.pathname === '/api/projects/-1' && init?.method === 'POST') {
    const { name, colour } = JSON.parse(String(init.body)) as { name: string; colour: string };
    if (projects.some((project) => project.name.toLowerCase() === name.toLowerCase())) {
      return json({ error: 'A project with that name already exists.' }, 409);
    }
    const project: Project = { id: Math.max(0, ...projects.map((other) => other.id)) + 1, name, colour };
    projects.push(project);
    return json({ success: true, result: project }, 201);
  }
  const projectMove = /^\/api\/threads\/project\/(\d+)$/.exec(url.pathname);
  if (projectMove && init?.method === 'POST') {
    const thread = `${url.searchParams.get('type')}:${projectMove[1]}`;
    const { project_id: projectId } = JSON.parse(String(init.body)) as { project_id: number | null };
    projectMoves.push({ thread, projectId });
    if (projectId == null) projectOf.delete(thread);
    else projectOf.set(thread, projectId);
    return json({ success: true, result: { turn_id: Number(projectMove[1]), project_id: projectId } });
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
    context_size: null,
  };
}

function userThread(turnId: number, messages: ConversationMessage[]): ConversationTurnBlock {
  return {
    turn_id: turnId, gist: names.get(`user:${turnId}`) ?? 'Museum planning', preview: messages[0]?.content ?? '', last_activity_at: null,
    working: false, duration_ms: 0, messages, type: 'user', archived: archivedThreads.has(`user:${turnId}`),
    context_size: null,
    project_id: projectOf.get(`user:${turnId}`) ?? null,
  };
}

/** One row of a thread listing, as the backend's summary shape sends it: the
 *  listing read names a thread, its block fills it in. */
function threadRow(turnId: number): ConversationThread {
  return {
    turn_id: turnId, last_activity_at: null, row_count: 2,
    preview: `Question ${turnId}`, gist: names.get(`user:${turnId}`) ?? null, type: 'user',
    context_size: null,
  };
}

/** One Escape, as a panel's document-level keydown listener sees it. */
function pressEscape(): void {
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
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

/** The back button this header used to lead with, replaced by the sidebar
 *  toggle. It is gone from every view, so tests assert no control carries this
 *  label. */
const BACK = 'button[aria-label="Back to threads"]';
/** The thread header's lead control now: the thread sidebar's toggle. */
const SIDEBAR_TOGGLE = 'button[aria-label="Threads sidebar"]';
const MENU = 'button[aria-label="Thread options"]';
/** The subagent pop-out, and the thread panel it can sit on top of. */
const POP_OUT = '.thread-panel--delegate';
const THREAD_SURFACE = '.thread-panel:not(.thread-panel--delegate)';
/** The pop-out header's button naming the thread that launched the subagent. */
const PARENT = 'button[aria-label^="Back to thread:"]';
const STOP_SUBAGENT = 'button[aria-label="Stop subagent"]';
const CLOSE_SUBAGENT = 'button[aria-label="Close subagent"]';

/** Click an item of the menu that is already open, by its label. The Project
 *  item's views are in the same menu, so getting to them is a click, not a
 *  fresh open. */
async function tap(panel: VueWrapper, label: string): Promise<void> {
  const item = panel.findAll('[role="menuitem"]').find((i) => i.text() === label);
  if (!item) throw new Error(`no "${label}" item in the thread menu`);
  await item.trigger('click');
}

/** Open the head's menu and pick the item labelled `label`. */
async function choose(panel: VueWrapper, label: string): Promise<void> {
  await panel.get(MENU).trigger('click');
  await tap(panel, label);
}

/** The labels of the head menu's items, read from an opened menu. */
async function menuItems(panel: VueWrapper): Promise<string[]> {
  await panel.get(MENU).trigger('click');
  const labels = panel.findAll('[role="menuitem"]').map((i) => i.text());
  await panel.get(MENU).trigger('click');
  return labels;
}

let wrapper: VueWrapper | null = null;

/**
 * The page's two panel instances, exactly as App mounts them: the thread panel,
 * and — mounted after it, so it paints over it — the same component in its
 * subagent pop-out mode. Each renders only what the store has open for it, so a
 * test that opens just a subagent sees just the pop-out, and one that opens a
 * thread and then a subagent sees the pop-out over the still-open thread.
 */
function openPanel(): { panel: VueWrapper; session: ReturnType<typeof useSessionStore> } {
  wrapper = mount(
    {
      components: { ThreadPanel },
      template: '<div><ThreadPanel /><ThreadPanel mode="delegate" /></div>',
    },
    { attachTo: document.body },
  );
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
  projects.length = 0;
  projectOf.clear();
  projectMoves.length = 0;
  threadsOfProject.clear();
  listReads.length = 0;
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

  it('puts keyboard focus on its close control when it opens, and returns it to the pill that opened it when it closes', async () => {
    serve = () => delegateBlock(SEARCH, [TASK, ANSWER]);
    const pill = document.createElement('button');
    document.body.append(pill);
    pill.focus();
    expect(document.activeElement).toBe(pill);
    const { panel, session } = openPanel();

    session.openDelegatePanel(SEARCH);
    await flushPromises();
    // Nothing is open under it and no agent row names a parent, so the lead
    // control of the pop-out is its close button — never a way back to the list.
    expect(panel.find(BACK).exists()).toBe(false);
    expect(document.activeElement).toBe(panel.find(POP_OUT + ' ' + CLOSE_SUBAGENT).element);

    await panel.find(POP_OUT + ' ' + CLOSE_SUBAGENT).trigger('click');
    await flushPromises();
    expect(session.panelDelegate).toBeNull();
    expect(document.activeElement).toBe(pill);
  });
});

describe('the subagent pop-out over what is open', () => {
  /** The agent row behind the pop-out's subagent: web_search's turn 12,
   *  launched by turn 77 of a user thread (`spawned_by_channel` 'user'). */
  function showAgentRow(over: Partial<Agent> = {}): void {
    const agents = useAgentsStore();
    agents.byId.set(7, {
      agent_id: 7,
      spawned_by_channel: 'user',
      spawned_in_turn: 77,
      type: 'web_search',
      prompt: 'Look up the museum opening hours',
      status: 'running',
      response_id: null,
      turn_id: SEARCH.turn_id,
      channel: SEARCH.channel,
      summary: 'Searching the museum hours',
      ...over,
    });
  }

  it('names the thread that launched the subagent, and its button closes the pop-out over the thread that stays open underneath', async () => {
    serve = (read) => (read.channel ? delegateBlock(SEARCH, [TASK, ANSWER]) : userThread(77, TRIP));
    showAgentRow();
    const { panel, session } = openPanel();

    session.openThreadPanel(77, 'user');
    await flushPromises();
    session.openDelegatePanel(SEARCH);
    await flushPromises();

    // The pop-out has no way back to the list; in its place is the launching
    // thread, titled with what the client already holds for it.
    expect(panel.find(POP_OUT + ' ' + BACK).exists()).toBe(false);
    const parent = panel.get(POP_OUT + ' ' + PARENT);
    expect(parent.attributes('aria-label')).toBe('Back to thread: Museum planning');
    expect(parent.text()).toContain('Museum planning');
    expect(panel.find(POP_OUT + ' header').text()).toContain('Web search');
    // The thread is still there under it — mounted, read once, with its rows.
    expect(panel.find(THREAD_SURFACE).text()).toContain('Happy to help plan it.');
    expect(reads.filter((r) => r.turnId === 77 && r.channel === null)).toHaveLength(1);

    await parent.trigger('click');
    await flushPromises();

    expect(session.panelDelegate).toBeNull();
    expect(session.panelThreadId).toBe(77);
    expect(session.panelType).toBe('user');
    expect(panel.find(POP_OUT).exists()).toBe(false);
    expect(panel.find(THREAD_SURFACE).text()).toContain('Happy to help plan it.');
  });

  it('opened from the Activity drawer over the home list, its parent button opens the thread the agent row names', async () => {
    serve = (read) => (read.channel ? delegateBlock(SEARCH, [TASK, ANSWER]) : userThread(77, TRIP));
    showAgentRow();
    const { panel, session } = openPanel();

    session.openDelegatePanel(SEARCH);
    await flushPromises();

    // Nothing is open underneath, so the title falls back to a plain "Thread" —
    // the button is still the launching turn the agent row names.
    expect(panel.get(POP_OUT + ' ' + PARENT).attributes('aria-label')).toBe('Back to thread: Thread');
    await panel.get(POP_OUT + ' ' + PARENT).trigger('click');
    await flushPromises();

    expect(session.panelDelegate).toBeNull();
    expect(session.panelThreadId).toBe(77);
    expect(session.panelType).toBe('user');
    expect(reads).toContainEqual({ turnId: 77, channel: null, type: 'user' });
    expect(panel.find(THREAD_SURFACE).text()).toContain('Happy to help plan it.');
  });

  it('a launched-from schedule names its thread as a scheduled one', async () => {
    serve = (read) => (read.channel ? delegateBlock(SEARCH, [TASK, ANSWER]) : userThread(77, TRIP));
    showAgentRow({ spawned_by_channel: 'schedule' });
    const { panel, session } = openPanel();

    session.openDelegatePanel(SEARCH);
    await flushPromises();
    await panel.get(POP_OUT + ' ' + PARENT).trigger('click');
    await flushPromises();

    expect(session.panelType).toBe('scheduled');
    expect(reads).toContainEqual({ turnId: 77, channel: null, type: 'scheduled' });
  });

  it('carries its one Stop only while the subagent runs, aimed at the subagent by its channel', async () => {
    serve = () => delegateBlock(SEARCH, [TASK], true);
    const { panel, session } = openPanel();

    session.openDelegatePanel(SEARCH);
    await flushPromises();

    // Running: the header's Stop, and no other stop anywhere in the pop-out —
    // its live line carries none.
    const stopsShown = panel.findAll(POP_OUT + ' button').filter((b) => /stop/i.test(b.attributes('aria-label') ?? ''));
    expect(stopsShown).toHaveLength(1);
    expect(stopsShown[0]!.text()).toContain('Stop subagent');

    // Settled: no Stop at all.
    serve = () => delegateBlock(SEARCH, [TASK, ANSWER], false);
    await panel.get(STOP_SUBAGENT).trigger('click');
    await flushPromises();

    expect(stops).toEqual(['/api/threads/12?channel=delegate%3Aweb_search']);
    expect(panel.find(POP_OUT + ' ' + STOP_SUBAGENT).exists()).toBe(false);
    expect(session.panelDelegate).toEqual(SEARCH);
    expect(panel.find(POP_OUT).text()).toContain('The museum opens at nine.');
  });

  it('shows no Stop for a subagent that had already settled when its transcript opened', async () => {
    serve = () => delegateBlock(SEARCH, [TASK, ANSWER], false);
    const { panel, session } = openPanel();

    session.openDelegatePanel(SEARCH);
    await flushPromises();

    expect(panel.find(STOP_SUBAGENT).exists()).toBe(false);
    expect(panel.find(POP_OUT + ' ' + CLOSE_SUBAGENT).exists()).toBe(true);
  });

  it('Escape closes the pop-out only, leaving the thread underneath open', async () => {
    serve = (read) => (read.channel ? delegateBlock(SEARCH, [TASK, ANSWER]) : userThread(77, TRIP));
    const { panel, session } = openPanel();

    session.openThreadPanel(77, 'user');
    await flushPromises();
    session.openDelegatePanel(SEARCH);
    await flushPromises();

    pressEscape();
    await flushPromises();

    expect(session.panelDelegate).toBeNull();
    expect(session.panelThreadId).toBe(77);
    expect(session.threadOpen).toBe(true);
    expect(panel.find(POP_OUT).exists()).toBe(false);
    expect(panel.find(THREAD_SURFACE).exists()).toBe(true);

    // A second Escape is the thread's: it goes back to the list.
    pressEscape();
    await flushPromises();
    expect(session.panelThreadId).toBeNull();
    expect(panel.find('.thread-panel').exists()).toBe(false);
  });

  it('Escape over the home list closes the pop-out and leaves the list open', async () => {
    serve = () => delegateBlock(SEARCH, [TASK, ANSWER]);
    const { panel, session } = openPanel();

    session.openDelegatePanel(SEARCH);
    await flushPromises();

    pressEscape();
    await flushPromises();

    expect(session.panelDelegate).toBeNull();
    expect(session.threadOpen).toBe(false);
    expect(panel.find('.thread-panel').exists()).toBe(false);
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

  it('a subagent pop-out opens OVER an open typed thread, which keeps its heading, its rows and its reply box; the pop-out has no reply box and its close returns to the thread', async () => {
    serve = (read) => (read.channel ? delegateBlock(SEARCH, [TASK, ANSWER]) : userThread(77, TRIP));
    const { panel, session } = openPanel();

    session.openThreadPanel(77, 'user');
    await flushPromises();
    expect(reads).toEqual([{ turnId: 77, channel: null, type: 'user' }]);
    expect(panel.find(THREAD_SURFACE + ' textarea').exists()).toBe(true);
    expect(panel.find(THREAD_SURFACE + ' header').text()).toContain('Museum planning');
    expect(panel.find(THREAD_SURFACE).text()).toContain('Happy to help plan it.');
    expect(panel.text()).not.toContain('Task from Chalie');

    session.openDelegatePanel(SEARCH);
    await flushPromises();
    // The pop-out reads its own transcript; the thread under it is left alone —
    // no re-read, no teardown, still mounted with its reply box.
    expect(reads).toEqual([
      { turnId: 77, channel: null, type: 'user' },
      { turnId: 12, channel: 'delegate:web_search', type: null },
    ]);
    expect(panel.find(POP_OUT).exists()).toBe(true);
    expect(panel.find(THREAD_SURFACE + ' textarea').exists()).toBe(true);
    expect(panel.find(THREAD_SURFACE + ' header').text()).toContain('Museum planning');
    expect(panel.find(THREAD_SURFACE).text()).toContain('Happy to help plan it.');
    // The pop-out is read-only and names the thread it was opened from.
    expect(panel.find(POP_OUT + ' textarea').exists()).toBe(false);
    expect(panel.find(POP_OUT + ' header').text()).toContain('Web search');
    expect(panel.find(POP_OUT).text()).toContain('The museum opens at nine.');
    expect(panel.find(POP_OUT).text()).toContain('Task from Chalie');
    expect(panel.find(POP_OUT + ' ' + PARENT).text()).toContain('Museum planning');

    await panel.get(POP_OUT + ' ' + CLOSE_SUBAGENT).trigger('click');
    await flushPromises();
    expect(session.panelDelegate).toBeNull();
    expect(session.panelThreadId).toBe(77);
    expect(panel.find(POP_OUT).exists()).toBe(false);
    expect(panel.find(THREAD_SURFACE).exists()).toBe(true);
    expect(panel.find(THREAD_SURFACE + ' textarea').exists()).toBe(true);
    expect(panel.find(THREAD_SURFACE).text()).toContain('Happy to help plan it.');
  });

  it('a typed thread shows an error once, above its own reply box, and a subagent pop-out opened over it shows it where the person is looking', async () => {
    serve = (read) => (read.channel ? delegateBlock(SEARCH, [TASK, ANSWER]) : userThread(77, TRIP));
    const { panel, session } = openPanel();

    session.openThreadPanel(77, 'user');
    await flushPromises();
    session.errorMessage = 'Provider quota exceeded';
    await flushPromises();
    const alerts = panel.findAll(THREAD_SURFACE + ' [role="alert"]');
    expect(alerts).toHaveLength(1);
    expect(alerts[0]!.text()).toContain('Provider quota exceeded');
    expect(panel.find('footer [role="alert"]').exists()).toBe(true);

    session.openDelegatePanel(SEARCH);
    await flushPromises();
    // The pop-out has no dock of its own, so it reports the failure itself; the
    // thread still open underneath keeps the one banner above its reply box.
    expect(panel.find(POP_OUT + ' textarea').exists()).toBe(false);
    expect(panel.findAll(POP_OUT + ' [role="alert"]').map((a) => a.text())).toEqual(['Provider quota exceeded']);
    expect(panel.findAll(THREAD_SURFACE + ' [role="alert"]').map((a) => a.text())).toEqual(['Provider quota exceeded']);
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
    expect(await menuItems(panel)).toEqual(['Archive', 'Rename', 'Project']);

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

  it('an archived thread opened from the Archived tab offers only Restore and no reply dock, stays open once restored, and archiving it again returns to the active list', async () => {
    archivedThreads.add('user:77');
    serve = () => userThread(77, TRIP);
    const { panel, session } = openPanel();
    session.showList(true);
    session.openThreadPanel(77, 'user');
    await flushPromises();
    expect(await menuItems(panel)).toEqual(['Restore']);
    // Nothing can be sent into an archived thread: its dock is gone, and what
    // stands in its place says why.
    expect(panel.find('.input-dock').exists()).toBe(false);
    expect(panel.get('.thread-panel__archived').text()).toBe('Archived. Restore it to reply.');

    await choose(panel, 'Restore');
    await flushPromises();

    expect(archives).toEqual([{ thread: 'user:77', archived: false }]);
    expect(session.panelThreadId).toBe(77);
    expect(panel.text()).toContain('Happy to help plan it.');
    expect(await menuItems(panel)).toEqual(['Archive', 'Rename', 'Project']);
    // Restored, the thread can be replied to again.
    expect(panel.find('.input-dock').exists()).toBe(true);
    expect(panel.find('.thread-panel__archived').exists()).toBe(false);
    expect(toastText()).toBe('Restored to your threads.');
    expect(undoButton()).toBeNull();

    await choose(panel, 'Archive');
    await flushPromises();
    expect(archives.at(-1)).toEqual({ thread: 'user:77', archived: true });
    expect(session.panelThreadId).toBeNull();
    expect(session.listArchived).toBe(false);
  });

  it('a thread still working cannot be archived from its menu', async () => {
    serve = () => userThread(77, TRIP);
    const { panel, session } = openPanel();
    session.openThreadPanel(77, 'user');
    await flushPromises();
    setTurnWorking(77, 'user', true);

    await panel.get(MENU).trigger('click');
    const archive = panel.findAll('[role="menuitem"]').find((i) => i.text() === 'Archive');
    if (!archive) throw new Error('no "Archive" item in the thread menu');
    expect((archive.element as HTMLButtonElement).disabled).toBe(true);
    expect(archive.attributes('title')).toBe('Archive once it finishes');

    // A disabled item says so and does nothing, however it is clicked.
    await archive.trigger('click');
    await flushPromises();
    expect(archives).toEqual([]);

    setTurnWorking(77, 'user', false);
  });

  it('closing the thread returns to the tab it is filed under, and a subagent transcript leaves the tab as it was', async () => {
    archivedThreads.add('user:78');
    serve = (read) => (read.channel ? delegateBlock(SEARCH, [TASK, ANSWER]) : userThread(read.turnId, TRIP));
    const { panel, session } = openPanel();

    // Nothing anywhere goes "back to threads": the thread sidebar's toggle in
    // the header is the way to the list, and Escape closes the thread itself.
    session.openThreadPanel(78, 'user');
    await flushPromises();
    expect(panel.find(BACK).exists()).toBe(false);
    expect(panel.find(SIDEBAR_TOGGLE).exists()).toBe(true);
    pressEscape();
    await flushPromises();
    expect(session.listArchived).toBe(true);

    session.openThreadPanel(77, 'user');
    await flushPromises();
    pressEscape();
    await flushPromises();
    expect(session.listArchived).toBe(false);

    // From the Archived tab, the pop-out opens over the list: it has no back
    // button, and closing it leaves the tab exactly as it was.
    session.showList(true);
    session.openDelegatePanel(SEARCH);
    await flushPromises();
    expect(panel.find(BACK).exists()).toBe(false);
    await panel.get(POP_OUT + ' ' + CLOSE_SUBAGENT).trigger('click');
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

  it('Escape after a refused name gives up the edit and its error', async () => {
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
    expect(panel.text()).toContain('That name is too long. Try a shorter one.');

    await field(panel).trigger('keydown', { key: 'Escape' });
    await flushPromises();

    expect(session.errorMessage).toBeFalsy();
    expect(panel.text()).not.toContain('That name is too long');
    expect(field(panel).exists()).toBe(false);
    expect(title(panel)).toBe('Museum planning');
    expect(renames).toHaveLength(1);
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

describe('filing a thread under a project', () => {
  /** The head's project chip, and the wrap the title follows. A thread filed
   *  under nothing shows neither: no placeholder, no back button. */
  const chip = (panel: VueWrapper) => panel.find('.thread-panel__header .project-threads__chip');
  const label = (panel: VueWrapper) => panel.find('.thread-panel__header .project-threads');
  /** The chip's fill, as the token of the project it names. */
  const fill = (panel: VueWrapper) => (chip(panel).element as HTMLElement).style.background;
  /** The row of the menu's Project view that says the thread is under it. */
  const filedUnder = (panel: VueWrapper) =>
    panel.findAll('[role="menuitemradio"]').find((row) => row.attributes('aria-checked') === 'true')?.text();
  /** Pick a row of the Project view: "No project" or one of the projects. */
  async function pick(panel: VueWrapper, name: string): Promise<void> {
    const row = panel.findAll('[role="menuitemradio"]').find((r) => r.text() === name);
    if (!row) throw new Error(`no "${name}" row in the thread menu's Project view`);
    await row.trigger('click');
  }

  const newName = (panel: VueWrapper) => panel.get<HTMLInputElement>('input[aria-label="Project name"]');
  const create = (panel: VueWrapper) => panel.get('form button[type="submit"]');
  const menuError = (panel: VueWrapper) => panel.find('.thread-menu [role="alert"]');

  it('a thread filed under a project shows that project as a label before its title, in the project\'s colour; an uncategorised thread shows no label', async () => {
    const PARIS = [msg('780', 'user', 'Book the Paris hotel', 78), msg('781', 'assistant', 'Which dates?', 78)];
    projects.push({ id: 1, name: 'Museum trip', colour: 'teal' });
    projectOf.set('user:77', 1);
    serve = (read) => (read.turnId === 78 ? userThread(78, PARIS) : userThread(77, TRIP));
    const { panel, session } = openPanel();

    session.openThreadPanel(78, 'user');
    await flushPromises();
    expect(chip(panel).exists()).toBe(false);
    // Nothing stands in its place either — no placeholder, no back button.
    expect(label(panel).exists()).toBe(false);
    expect(panel.find(BACK).exists()).toBe(false);

    session.openThreadPanel(77, 'user');
    await flushPromises();
    expect(chip(panel).text()).toBe('Museum trip');
    expect(fill(panel)).toBe('var(--project-teal)');
    // Before the title, not after it.
    expect(label(panel).element.nextElementSibling?.classList.contains('thread-panel__title')).toBe(true);
  });

  it('a project chosen under Project files the thread there and shows its label, comes back checked when the menu is reopened, and "No project" takes it out again', async () => {
    projects.push({ id: 1, name: 'Museum trip', colour: 'teal' }, { id: 2, name: 'Flat renovation', colour: 'blue' });
    serve = () => userThread(77, TRIP);
    const { panel, session } = openPanel();
    session.openThreadPanel(77, 'user');
    await flushPromises();
    expect(chip(panel).exists()).toBe(false);

    await choose(panel, 'Project');
    expect(filedUnder(panel)).toBe('No project');

    await pick(panel, 'Museum trip');
    await flushPromises();

    expect(projectMoves).toEqual([{ thread: 'user:77', projectId: 1 }]);
    expect(chip(panel).text()).toBe('Museum trip');
    expect(fill(panel)).toBe('var(--project-teal)');
    expect(session.errorMessage).toBeFalsy();

    await choose(panel, 'Project');
    expect(filedUnder(panel)).toBe('Museum trip');

    await pick(panel, 'No project');
    await flushPromises();

    expect(projectMoves).toEqual([
      { thread: 'user:77', projectId: 1 },
      { thread: 'user:77', projectId: null },
    ]);
    expect(chip(panel).exists()).toBe(false);
    expect(session.errorMessage).toBeFalsy();
  });

  it('"New project…" with a typed name and a colour clicked makes that project, files the thread under it, and shows its label', async () => {
    projects.push({ id: 1, name: 'Museum trip', colour: 'teal' });
    serve = () => userThread(77, TRIP);
    const { panel, session } = openPanel();
    session.openThreadPanel(77, 'user');
    await flushPromises();

    await choose(panel, 'Project');
    await tap(panel, 'New project…');
    await newName(panel).setValue('Saturday removals');
    await panel.get('button[aria-label="Teal"]').trigger('click');
    await create(panel).trigger('click');
    await flushPromises();

    // What the head shows is the project the backend made, with the colour
    // clicked: the id it filed the thread under, resolved through the listing.
    expect(projectMoves).toEqual([{ thread: 'user:77', projectId: 2 }]);
    expect(chip(panel).text()).toBe('Saturday removals');
    expect(fill(panel)).toBe('var(--project-teal)');
    expect(panel.find('[role="menu"]').exists()).toBe(false);
    expect(session.errorMessage).toBeFalsy();

    await choose(panel, 'Project');
    expect(filedUnder(panel)).toBe('Saturday removals');
  });

  it('a project name the server refuses is shown in the menu and files nothing, and editing the name clears it', async () => {
    projects.push({ id: 1, name: 'Museum trip', colour: 'teal' });
    serve = () => userThread(77, TRIP);
    const { panel, session } = openPanel();
    session.openThreadPanel(77, 'user');
    await flushPromises();

    await choose(panel, 'Project');
    await tap(panel, 'New project…');
    await newName(panel).setValue('museum TRIP');
    await create(panel).trigger('click');
    await flushPromises();

    expect(menuError(panel).text()).toBe('A project with that name already exists.');
    expect(projectMoves).toEqual([]);
    expect(chip(panel).exists()).toBe(false);
    // Left where they were, name still typed, to fix it.
    expect(panel.find('[role="menu"]').exists()).toBe(true);
    expect(newName(panel).element.value).toBe('museum TRIP');
    expect(session.errorMessage).toBeFalsy();

    await newName(panel).setValue('museum TRIP, Saturday');
    await flushPromises();
    expect(menuError(panel).exists()).toBe(false);
  });
});

describe("the thread's project menu", () => {
  const chip = (panel: VueWrapper) => panel.get('.thread-panel__header .project-threads__chip');
  const menu = (panel: VueWrapper) => panel.find('.project-threads__menu');
  const items = (panel: VueWrapper) => panel.findAll('.project-threads__menu [role="menuitem"]');
  /** The reads that asked for one project's threads — the chip's menu, not the
   *  Archived tab's count read. */
  const projectReads = () => listReads.filter((read) => read.project !== null);

  beforeEach(() => {
    projects.push({ id: 1, name: 'Museum trip', colour: 'teal' }, { id: 2, name: 'Flat renovation', colour: 'blue' });
    projectOf.set('user:77', 1);
    projectOf.set('user:78', 1);
    projectOf.set('user:79', 2);
    // Newest first, as the backend lists a group's threads.
    threadsOfProject.set(1, [78, 77]);
    threadsOfProject.set(2, [79]);
    const PARIS = [msg('780', 'user', 'Book the Paris hotel', 78), msg('781', 'assistant', 'Which dates?', 78)];
    serve = (read) => userThread(read.turnId, read.turnId === 78 ? PARIS : TRIP);
  });

  it('the project chip hangs that project’s threads only; the open one is current and another row opens it', async () => {
    const { panel, session } = openPanel();
    session.openThreadPanel(77, 'user');
    await flushPromises();

    expect(chip(panel).attributes('aria-haspopup')).toBe('menu');
    expect(chip(panel).attributes('aria-expanded')).toBe('false');
    expect(menu(panel).exists()).toBe(false);

    await chip(panel).trigger('click');
    await flushPromises();

    // The very read the home list's group for this project makes.
    expect(projectReads()).toEqual([{ limit: 10, page: 1, archived: '0', project: '1' }]);
    expect(chip(panel).attributes('aria-expanded')).toBe('true');
    // Only this project's threads: turn 79 of the other project is not offered.
    expect(items(panel).map((item) => item.text())).toEqual(['Question 78', 'Question 77']);
    expect(items(panel).map((item) => item.attributes('aria-current'))).toEqual([undefined, 'true']);
    // The keyboard starts inside the menu, on its first row.
    expect(document.activeElement).toBe(items(panel)[0].element);

    await items(panel)[0].trigger('click');
    await flushPromises();

    expect(session.panelThreadId).toBe(78);
    expect(reads.at(-1)).toEqual({ turnId: 78, channel: null, type: 'user' });
    expect(panel.text()).toContain('Book the Paris hotel');
    // The menu pointed at what the panel now holds, so it is put away.
    expect(menu(panel).exists()).toBe(false);
  });

  it('an archived thread of the project is not offered', async () => {
    archivedThreads.add('user:78');
    const { panel, session } = openPanel();
    session.openThreadPanel(77, 'user');
    await flushPromises();

    await chip(panel).trigger('click');
    await flushPromises();

    expect(items(panel).map((item) => item.text())).toEqual(['Question 77']);
  });

  it('Escape closes the project menu and keeps the thread open, handing focus back to the chip', async () => {
    const { panel, session } = openPanel();
    session.openThreadPanel(77, 'user');
    await flushPromises();

    await chip(panel).trigger('click');
    await flushPromises();
    expect(menu(panel).exists()).toBe(true);

    await menu(panel).trigger('keydown', { key: 'Escape' });
    await flushPromises();

    expect(menu(panel).exists()).toBe(false);
    // Escape stopped at the menu: the thread is still open.
    expect(session.panelThreadId).toBe(77);
    expect(document.activeElement).toBe(chip(panel).element);
  });

  it('a click outside the chip and its menu closes it, and one inside it does not', async () => {
    threadsOfProject.set(1, Array.from({ length: 12 }, (_, i) => 112 - i));
    const { panel, session } = openPanel();
    session.openThreadPanel(77, 'user');
    await flushPromises();

    await chip(panel).trigger('click');
    await flushPromises();
    expect(items(panel)).toHaveLength(10);

    // A real click, landing on the menu's own "Show older": the click's path
    // names the menu, so nothing closes — and the next ten come in under it.
    (panel.get('.project-threads__older').element as HTMLElement).click();
    await flushPromises();
    expect(menu(panel).exists()).toBe(true);
    expect(items(panel)).toHaveLength(12);
    expect(projectReads().map((read) => read.page)).toEqual([1, 2]);
    // The project has no further page, so it stops offering one.
    expect(panel.find('.project-threads__older').exists()).toBe(false);

    // A click anywhere else on the page is the way out.
    const elsewhere = document.createElement('button');
    document.body.append(elsewhere);
    elsewhere.click();
    await flushPromises();
    expect(menu(panel).exists()).toBe(false);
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
