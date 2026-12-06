// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import { flushPromises, mount } from '@vue/test-utils';
import type { WsPushEvent } from '@chalie/shared';
import type { ConversationMessage, ConversationTurnBlock, DelegateTurnBlock, ToolCallChip, ToolCallDetail } from '../../api/conversation';

const TURN = 61;
const STARTED_AT = '2026-01-01T09:00:00Z';

type Params = Record<string, unknown>;

const backend = {
  thread: null as ConversationTurnBlock | null,
  calls: new Map<number, ToolCallDetail>(),
  failing: new Set<number>(),
  holding: false,
  held: [] as Array<{ id: number; release: () => void }>,
  reads: [] as number[],
};

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
}

function answerCallRead(id: number): Response {
  if (backend.failing.has(id)) return json({ error: 'Could not read the tool call' }, 500);
  const call = backend.calls.get(id);
  return call ? json({ success: true, result: call }) : json({ error: 'Tool call not found' }, 404);
}

async function fakeBackend(input: RequestInfo | URL): Promise<Response> {
  const url = new URL(String(input), 'http://chalie.test');
  const callRead = /^\/api\/tool-calls\/(\d+)$/.exec(url.pathname);
  if (callRead) {
    const id = Number(callRead[1]);
    backend.reads.push(id);
    const answer = answerCallRead(id);
    if (!backend.holding) return answer;
    return new Promise((resolve) => backend.held.push({ id, release: () => resolve(answer) }));
  }
  const channel = url.searchParams.get('channel');
  const transcriptRead = /^\/api\/threads\/(\d+)$/.exec(url.pathname);
  if (transcriptRead && channel !== null) return json({ success: true, result: transcript(Number(transcriptRead[1]), channel) });
  if (url.pathname === `/api/threads/${TURN}` && backend.thread) return json({ success: true, result: backend.thread });
  return json({ error: 'unrouted' }, 404);
}

function transcript(turnId: number, channel: string): DelegateTurnBlock {
  return {
    turn_id: turnId, gist: null, preview: 'The task', last_activity_at: null,
    working: false, duration_ms: 0, type: null, channel,
    context_size: null,
    messages: [{
      id: `${turnId}0`, role: 'user', content: 'The task', timestamp: '2026-01-01 09:00:00',
      created_at: STARTED_AT, turn_id: turnId,
    }],
  };
}

function releaseHeld(): void {
  for (const h of backend.held.splice(0)) h.release();
}

function call(id: number, tool_name: string, summary: string, params: Params, over: Partial<ToolCallDetail> = {}): ToolCallDetail {
  const state = over.state ?? 'done';
  return {
    id, tool_name, params, summary, state, delegate: null, pages: [],
    created_at: '2026-01-01T09:00:01Z',
    ended_at: state === 'started' ? null : '2026-01-01T09:00:02Z',
    result: state === 'started' ? null : `[${tool_name}(status=success)]\n{"ok":true}\n[end:${tool_name}]`,
    ...over,
  };
}

function serve(...calls: ToolCallDetail[]): ToolCallChip[] {
  return calls.map((c) => {
    backend.calls.set(c.id, c);
    return { id: c.id, tool_name: c.tool_name, params: c.params, summary: c.summary, state: c.state, ended_at: c.ended_at, delegate: c.delegate };
  });
}

function row(id: number, role: ConversationMessage['role'], content: string, extra: Partial<ConversationMessage> = {}): ConversationMessage {
  return {
    id: String(id), role, content, timestamp: '2026-01-01 09:00:00',
    created_at: STARTED_AT, turn_id: TURN, ...extra,
  };
}

function block(messages: ConversationMessage[], working: boolean): ConversationTurnBlock {
  return {
    turn_id: TURN, gist: null, preview: messages[0]!.content, last_activity_at: null,
    working, duration_ms: 0, messages, type: 'user',
    context_size: null,
  };
}

const QUESTION = row(600, 'user', 'Sort out my Saturday trip to Gozo');
const ANSWER = row(602, 'assistant', 'Your trip is sorted.', { settled: true, created_at: '2026-01-01T09:00:30Z' });

function subagentFrame(channel: string, turnId: number, state: 'working' | 'completed'): WsPushEvent {
  return {
    id: turnId, channel, type: null, turn_id: turnId,
    started_at: '2026-01-01T09:00:02Z', ended_at: state === 'working' ? null : '2026-01-01T09:01:00Z',
    cancel_requested: false, state, stop_reason: null,
  } as unknown as WsPushEvent;
}

function toolFrame(c: ToolCallDetail): WsPushEvent {
  return { tool_name: c.tool_name, id: c.id, turn_id: TURN, type: 'user', state: c.state, summary: c.summary, params: c.params } as unknown as WsPushEvent;
}

let teardown: (() => void) | null = null;

async function makeWorld() {
  vi.resetModules();
  backend.thread = null;
  backend.calls = new Map();
  backend.failing = new Set();
  backend.holding = false;
  backend.held = [];
  backend.reads = [];
  vi.stubGlobal('fetch', fakeBackend);
  const pinia = await import('pinia');
  pinia.setActivePinia(pinia.createPinia());
  const turnDom = await import('../../utils/turnDom');
  const liveActTrail = await import('../../utils/liveActTrail');
  const { dispatchDrift, registerSessionHooks } = await import('../../utils/driftDispatcher');
  const { useSessionStore } = await import('../../stores/session');
  const { default: View } = await import('./TurnView.vue');
  registerSessionHooks({
    getPanelThreadId: () => null,
    getPanelType: () => 'user',
    setErrorMessage: () => {},
    finishTurn: async () => {},
  });
  const el = document.body.appendChild(document.createElement('div'));
  turnDom.registerSurface({ id: 'spine', type: 'user', container: el, component: View });
  teardown = () => {
    turnDom.clearSurfaceContainer(el);
    liveActTrail.clearAll('user');
    el.remove();
  };
  return {
    el,
    session: useSessionStore(),
    settled: async (...calls: ToolCallDetail[]) => {
      turnDom.upsertTurnToSurfaces(block([QUESTION, row(601, 'assistant', '', { tool_calls: serve(...calls) }), ANSWER], false), 'user');
      await flushPromises();
      await openSteps(el);
    },
    working: async () => {
      turnDom.upsertTurnToSurfaces(block([QUESTION], true), 'user');
      turnDom.setTurnWorking(TURN, 'user', true);
      await flushPromises();
    },
    send: async (data: WsPushEvent | Record<string, unknown>) => {
      dispatchDrift(data as WsPushEvent);
      await flushPromises();
    },
  };
}

afterEach(() => {
  teardown?.();
  teardown = null;
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

async function openSteps(root: Element): Promise<void> {
  for (const s of root.querySelectorAll('.step__summary')) {
    const toggle = s.closest('button')!;
    if (toggle.getAttribute('aria-expanded') === 'false') toggle.click();
  }
  await nextTick();
}

function rowNamed(root: Element, summary: string): HTMLElement {
  const found = [...root.querySelectorAll<HTMLElement>('.call')].filter((r) => r.querySelector('.call__summary')?.textContent === summary);
  expect(found).toHaveLength(1);
  return found[0]!;
}

const controlled = (r: HTMLElement): HTMLElement | null => document.getElementById(r.getAttribute('aria-controls') ?? '');

function detailOf(r: HTMLElement): HTMLElement {
  const d = controlled(r);
  expect(d).not.toBeNull();
  return d!;
}

function isLoading(d: HTMLElement): boolean {
  return d.querySelector('[role="status"][aria-busy="true"]') !== null;
}

async function open(r: HTMLElement): Promise<HTMLElement> {
  expect(r.closest('[inert]')).toBeNull();
  r.click();
  await flushPromises();
  expect(r.getAttribute('aria-expanded')).toBe('true');
  return detailOf(r);
}

const heading = (d: Element) => d.querySelector('.call-detail__heading')?.textContent ?? null;
const fields = (d: Element) => [...d.querySelectorAll('dl > div')].map((f) => [f.querySelector('dt')!.textContent, f.querySelector('dd')!.textContent]);
const pages = (d: Element) => [...d.querySelectorAll('ol > li')].map((li) => [...li.querySelectorAll('p')].map((p) => p.textContent));
const code = (d: Element) => d.querySelector('pre')?.textContent ?? null;
const transcriptButtons = (d: Element) => [...d.querySelectorAll<HTMLButtonElement>('button')].filter((b) => b.textContent?.includes('Open transcript'));

describe('what an opened call shows, by its kind', () => {
  it('a browser call is headed by its action and shows what that action acted on — the address it opened, the text it searched for, what it clicked, why it handed over, the field and value it filled, the section it read — and the pages it reached; a scroll shows its action alone', async () => {
    const w = await makeWorld();
    const timetable = { title: 'Gozo ferry timetable', url: 'https://ferries.example/gozo' };
    await w.settled(
      call(6201, 'browser', 'Opening the timetable', { action: 'open', url: 'https://ferries.example/gozo' }, { pages: [timetable] }),
      call(6202, 'browser', 'Finding Saturday', { action: 'find', query: 'Saturday' }, { pages: [timetable] }),
      call(6203, 'browser', 'Clicking Book now', { action: 'click', target: 'Book now' }),
      call(6204, 'browser', 'Handing over the payment', { action: 'handoff', reason: 'The booking page needs your card details' }),
      call(6205, 'browser', 'Entering the passengers', { action: 'fill', target: '#passengers', value: '2' }),
      call(6206, 'browser', 'Reading the departures', { action: 'read', section: 'Saturday departures' }),
      call(6207, 'browser', 'Scrolling down', { action: 'scroll', direction: 'down' }),
    );

    const shown = async (summary: string) => {
      const d = await open(rowNamed(w.el, summary));
      return { heading: heading(d), fields: fields(d), pages: pages(d) };
    };
    expect(await shown('Opening the timetable')).toEqual({
      heading: 'open', fields: [['Url', 'https://ferries.example/gozo']], pages: [['Gozo ferry timetable', 'https://ferries.example/gozo']],
    });
    expect(await shown('Finding Saturday')).toEqual({
      heading: 'find', fields: [['Query', 'Saturday']], pages: [['Gozo ferry timetable', 'https://ferries.example/gozo']],
    });
    expect(await shown('Clicking Book now')).toEqual({ heading: 'click', fields: [['Target', 'Book now']], pages: [] });
    expect(await shown('Handing over the payment')).toEqual({
      heading: 'handoff', fields: [['Reason', 'The booking page needs your card details']], pages: [],
    });
    expect(await shown('Entering the passengers')).toEqual({ heading: 'fill', fields: [['Target', '#passengers'], ['Value', '2']], pages: [] });
    expect(await shown('Reading the departures')).toEqual({ heading: 'read', fields: [['Section', 'Saturday departures']], pages: [] });
    expect(await shown('Scrolling down')).toEqual({ heading: 'scroll', fields: [], pages: [] });
  });

  it('a delegate shows what it was asked — a browsing one also the pages it visited, in order — and "Open transcript" opens its transcript; a delegate call without a transcript has no way in, nor has a message sent into a running subagent, which shows its arguments', async () => {
    const w = await makeWorld();
    const browsing = { channel: 'delegate:web_browse', turn_id: 21 };
    const searching = { channel: 'delegate:web_search', turn_id: 22 };
    const subtask = { channel: 'delegate:subtask', turn_id: 23 };
    await w.settled(
      call(6301, 'web_browse', 'Comparing ferry fares', { instructions: 'Find the cheapest Gozo crossing' }, {
        delegate: browsing,
        pages: [
          { title: 'Ferry fares', url: 'https://ferries.example/fares' },
          { title: 'Fast ferry', url: 'https://fastferry.example/' },
        ],
      }),
      call(6302, 'web_search', 'Searching for ferry strikes', { instructions: 'Search for Gozo ferry strikes this week' }, { delegate: searching }),
      call(6303, 'subtask', 'Booking the return ferry', { action: 'start', instructions: 'Also check the return times' }, { delegate: subtask }),
      call(6304, 'code_agent', 'Fixing the fare parser', { instructions: 'Refactor the fare parser' }),
      call(6305, 'message_subagent', 'Asking the booking subtask for times', { agent_id: 7, message: 'Only morning crossings' }),
    );

    const browse = await open(rowNamed(w.el, 'Comparing ferry fares'));
    expect(fields(browse)).toEqual([['Instructions', 'Find the cheapest Gozo crossing']]);
    expect(pages(browse)).toEqual([
      ['Ferry fares', 'https://ferries.example/fares'],
      ['Fast ferry', 'https://fastferry.example/'],
    ]);
    const search = await open(rowNamed(w.el, 'Searching for ferry strikes'));
    expect(fields(search)).toEqual([['Instructions', 'Search for Gozo ferry strikes this week']]);
    const started = await open(rowNamed(w.el, 'Booking the return ferry'));
    expect(fields(started)).toEqual([['Instructions', 'Also check the return times']]);
    const unlinked = await open(rowNamed(w.el, 'Fixing the fare parser'));
    expect(fields(unlinked)).toEqual([['Instructions', 'Refactor the fare parser']]);
    expect(transcriptButtons(unlinked)).toHaveLength(0);
    const message = await open(rowNamed(w.el, 'Asking the booking subtask for times'));
    expect(heading(message)).toBeNull();
    expect(fields(message)).toEqual([['Agent id', '7'], ['Message', 'Only morning crossings']]);
    expect(transcriptButtons(message)).toHaveLength(0);

    for (const [d, ref] of [[browse, browsing], [search, searching], [started, subtask]] as const) {
      const buttons = transcriptButtons(d);
      expect(buttons).toHaveLength(1);
      buttons[0]!.click();
      expect(w.session.panelDelegate).toEqual(ref);
    }
  });

  it('the transcript "Open transcript" opens is headed by its call\'s summary, and by its subagent\'s type when the call has none', async () => {
    const w = await makeWorld();
    const { default: ThreadPanel } = await import('./ThreadPanel.vue');
    const panel = mount(ThreadPanel, { props: { mode: 'delegate' }, attachTo: document.body });
    const closeWorld = teardown;
    teardown = () => {
      panel.unmount();
      closeWorld?.();
    };
    const searching = { channel: 'delegate:web_search', turn_id: 24 };
    const browsing = { channel: 'delegate:web_browse', turn_id: 25 };
    await w.settled(
      call(6311, 'web_search', 'Searching for ferry strikes', { instructions: 'Search for Gozo ferry strikes this week' }, { delegate: searching }),
      call(6312, 'web_browse', '', { instructions: 'Find the cheapest Gozo crossing' }, { delegate: browsing }),
    );
    const panelHeading = () => document.querySelector('.thread-panel__title')?.textContent ?? null;

    transcriptButtons(await open(rowNamed(w.el, 'Searching for ferry strikes')))[0]!.click();
    await flushPromises();
    expect(w.session.panelDelegate).toEqual(searching);
    expect(panelHeading()).toBe('Searching for ferry strikes');

    transcriptButtons(await open(rowNamed(w.el, 'web_browse')))[0]!.click();
    await flushPromises();
    expect(w.session.panelDelegate).toEqual(browsing);
    expect(panelHeading()).toBe('Web browsing');
  });

  it('an email call is headed by its action and lists what it was given in a fixed order, skipping the empty; any other call is headed by its action and shows every other argument, a nested one as JSON', async () => {
    const w = await makeWorld();
    await w.settled(
      call(6401, 'email', 'Sending the ferry details', {
        action: 'send', attachments: ['/home/user/ticket.pdf'], body: 'See you Saturday.', subject: 'Ferry on Saturday', cc: '', to: 'sam@example.com', date_from: null,
      }),
      call(6402, '_mcp_tracker_get_issue', 'Reading issue 7', { action: 'get', repo: 'acme/ferries', number: 7, filters: { labels: ['bug'], state: 'open' } }),
      call(6403, 'calendar', 'Adding the ferry', { action: 'create_event', title: 'Ferry to Gozo', start: '2026-01-03T09:00' }),
    );

    const email = await open(rowNamed(w.el, 'Sending the ferry details'));
    expect(heading(email)).toBe('send');
    expect(fields(email)).toEqual([
      ['To', 'sam@example.com'],
      ['Subject', 'Ferry on Saturday'],
      ['Body', 'See you Saturday.'],
      ['Attachments', '/home/user/ticket.pdf'],
    ]);

    const mcp = await open(rowNamed(w.el, 'Reading issue 7'));
    expect(heading(mcp)).toBe('get');
    expect(fields(mcp)).toEqual([
      ['Repo', 'acme/ferries'],
      ['Number', '7'],
      ['Filters', JSON.stringify({ labels: ['bug'], state: 'open' }, null, 2)],
    ]);
    expect([...mcp.querySelectorAll('dd')].map((dd) => dd.classList.contains('call-detail__code'))).toEqual([false, false, true]);

    const builtIn = await open(rowNamed(w.el, 'Adding the ferry'));
    expect(heading(builtIn)).toBe('create_event');
    expect(fields(builtIn)).toEqual([['Title', 'Ferry to Gozo'], ['Start', '2026-01-03T09:00']]);
  });
});

describe('opening and reading a call', () => {
  it('each row is a button that opens its call under it and closes it again, saying which it is and naming what it opened; a settled call is read once however often it is opened, and each call on its own', async () => {
    const w = await makeWorld();
    await w.settled(
      call(6501, 'bash', 'Running the tests', { command: 'pytest -q' }),
      call(6502, 'read', 'Reading the lease', { source: 'lease-2026.pdf' }),
    );
    const tests = rowNamed(w.el, 'Running the tests');
    const lease = rowNamed(w.el, 'Reading the lease');
    expect([tests.tagName, lease.tagName]).toEqual(['BUTTON', 'BUTTON']);
    expect(tests.getAttribute('aria-expanded')).toBe('false');
    expect(controlled(tests)).toBeNull();

    const first = await open(tests);
    expect(code(first)).toBe('pytest -q');
    tests.click();
    await nextTick();
    expect(tests.getAttribute('aria-expanded')).toBe('false');
    expect(controlled(tests)).toBeNull();
    expect(code(await open(tests))).toBe('pytest -q');
    expect(backend.reads).toEqual([6501]);

    expect((await open(lease)).textContent).toContain('lease-2026.pdf');
    expect(lease.getAttribute('aria-controls')).not.toBe(tests.getAttribute('aria-controls'));
    expect(backend.reads).toEqual([6501, 6502]);
  });

  it('a running call opened while it runs keeps what it read on screen while its settled read loads, even when the refetch returns the row that made it meanwhile, and stays open; the settled call is read once more, and no more, and shows when that read lands', async () => {
    const w = await makeWorld();
    await w.working();
    const params = { action: 'open', url: 'https://ferries.example/gozo' };
    const running = call(9301, 'browser', 'Opening the timetable', params, { state: 'started' });
    const done = call(9301, 'browser', 'Opening the timetable', params, {
      pages: [{ title: 'Gozo ferry timetable', url: 'https://ferries.example/gozo' }],
    });
    serve(running);
    await w.send(toolFrame(running));
    await openSteps(w.el);

    const live = rowNamed(w.el.querySelector('.activity')!, 'Opening the timetable');
    const whileRunning = await open(live);
    expect(heading(whileRunning)).toBe('open');
    expect(fields(whileRunning)).toEqual([['Url', 'https://ferries.example/gozo']]);
    expect(pages(whileRunning)).toEqual([]);
    expect(backend.reads).toEqual([9301]);

    backend.holding = true;
    serve(done);
    await w.send(toolFrame(done));
    expect(backend.reads).toEqual([9301, 9301]);
    const settling = detailOf(rowNamed(w.el.querySelector('.activity')!, 'Opening the timetable'));
    expect(isLoading(settling)).toBe(false);
    expect(heading(settling)).toBe('open');
    expect(fields(settling)).toEqual([['Url', 'https://ferries.example/gozo']]);

    backend.thread = block([QUESTION, row(611, 'assistant', '', { tool_calls: serve(done) })], true);
    await w.send({ status: 'updated', turn_id: TURN, type: 'user' });
    expect(w.el.querySelector('.step:not(.activity)')).toBeNull();
    const stored = rowNamed(w.el.querySelector('.activity')!, 'Opening the timetable');
    expect(stored.getAttribute('aria-expanded')).toBe('true');
    const moved = detailOf(stored);
    expect(isLoading(moved)).toBe(false);
    expect(heading(moved)).toBe('open');
    expect(fields(moved)).toEqual([['Url', 'https://ferries.example/gozo']]);
    expect(pages(moved)).toEqual([]);
    expect(backend.reads).toEqual([9301, 9301]);

    releaseHeld();
    backend.holding = false;
    await flushPromises();
    expect(pages(detailOf(stored))).toEqual([['Gozo ferry timetable', 'https://ferries.example/gozo']]);
    expect(backend.reads).toEqual([9301, 9301]);
  });

  it('a call being read shows only a loading placeholder; a read that fails says so, names the call in the console, and is tried afresh when the row is opened again', async () => {
    const w = await makeWorld();
    await w.settled(
      call(6701, 'bash', 'Running the tests', { command: 'pytest -q' }),
      call(6702, 'bash', 'Checking the deposit', { command: 'python check_deposit.py' }),
    );

    backend.holding = true;
    const tests = rowNamed(w.el, 'Running the tests');
    tests.click();
    await flushPromises();
    expect(isLoading(detailOf(tests))).toBe(true);
    expect(detailOf(tests).textContent?.trim()).toBe('');
    releaseHeld();
    backend.holding = false;
    await flushPromises();
    expect(code(detailOf(tests))).toBe('pytest -q');
    expect(isLoading(detailOf(tests))).toBe(false);

    backend.failing.add(6702);
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
    const deposit = rowNamed(w.el, 'Checking the deposit');
    const failed = await open(deposit);
    expect(failed.textContent?.trim()).toBe("Couldn't load this call.");
    expect(errors).toHaveBeenCalledWith(expect.stringContaining('6702'), expect.anything());

    backend.failing.delete(6702);
    deposit.click();
    await nextTick();
    const retried = await open(deposit);
    expect(code(retried)).toBe('python check_deposit.py');
    expect(retried.textContent).not.toContain("Couldn't load this call.");
    expect(backend.reads.filter((id) => id === 6702)).toHaveLength(2);
  });

  it('a read made while a call ran that answers after the settled call\'s read never replaces it, on screen or when the row is opened again', async () => {
    const w = await makeWorld();
    await w.working();
    const params = { action: 'open', url: 'https://ferries.example/gozo' };
    const running = call(9401, 'browser', 'Opening the timetable', params, { state: 'started' });
    const done = call(9401, 'browser', 'Opening the timetable', params, {
      pages: [{ title: 'Gozo ferry timetable', url: 'https://ferries.example/gozo' }],
    });
    serve(running);
    await w.send(toolFrame(running));
    await openSteps(w.el);

    backend.holding = true;
    const live = rowNamed(w.el, 'Opening the timetable');
    live.click();
    await flushPromises();
    serve(done);
    await w.send(toolFrame(done));
    const [whileRunning, settled] = backend.held.splice(0);
    expect([whileRunning!.id, settled!.id]).toEqual([9401, 9401]);
    backend.holding = false;

    settled!.release();
    await flushPromises();
    const timetable = [['Gozo ferry timetable', 'https://ferries.example/gozo']];
    expect(pages(detailOf(live))).toEqual(timetable);
    whileRunning!.release();
    await flushPromises();
    expect(pages(detailOf(live))).toEqual(timetable);

    live.click();
    await nextTick();
    live.click();
    await nextTick();
    expect(pages(detailOf(live))).toEqual(timetable);
    await flushPromises();
    expect(pages(detailOf(live))).toEqual(timetable);
    expect(backend.reads).toEqual([9401, 9401]);
  });

  it('a chat subagent\'s call opened while its subagent works is read again once that subagent ends, then lists every page it went through, and is read no more after', async () => {
    const w = await makeWorld();
    const params = { instructions: 'Find the cheapest Gozo crossing' };
    const fares = { title: 'Ferry fares', url: 'https://ferries.example/fares' };
    const fast = { title: 'Fast ferry', url: 'https://fastferry.example/' };
    await w.settled(call(9501, 'web_browse', 'Comparing ferry fares', params, {
      delegate: { channel: 'delegate:web_browse', turn_id: 21, working: true }, pages: [fares],
    }));
    const browse = rowNamed(w.el, 'Comparing ferry fares');
    expect(pages(await open(browse))).toEqual([['Ferry fares', 'https://ferries.example/fares']]);
    expect(backend.reads).toEqual([9501]);

    await w.send(subagentFrame('delegate:web_browse', 21, 'working'));
    expect(backend.reads).toEqual([9501]);

    serve(call(9501, 'web_browse', 'Comparing ferry fares', params, {
      delegate: { channel: 'delegate:web_browse', turn_id: 21, working: false }, pages: [fares, fast],
    }));
    await w.send(subagentFrame('delegate:web_browse', 21, 'completed'));
    expect(backend.reads).toEqual([9501, 9501]);
    expect(pages(detailOf(browse))).toEqual([
      ['Ferry fares', 'https://ferries.example/fares'],
      ['Fast ferry', 'https://fastferry.example/'],
    ]);

    await w.send(subagentFrame('delegate:web_browse', 21, 'completed'));
    browse.click();
    await nextTick();
    expect(pages(await open(browse))).toEqual([
      ['Ferry fares', 'https://ferries.example/fares'],
      ['Fast ferry', 'https://fastferry.example/'],
    ]);
    expect(backend.reads).toEqual([9501, 9501]);
  });

  it('a chat subagent\'s call opened just as its subagent ends sets aside the read made while it worked for one made after', async () => {
    const w = await makeWorld();
    const params = { instructions: 'Price the fast ferry' };
    const fares = { title: 'Ferry fares', url: 'https://ferries.example/fares' };
    const fast = { title: 'Fast ferry', url: 'https://fastferry.example/' };
    await w.settled(call(9701, 'web_browse', 'Pricing the fast ferry', params, {
      delegate: { channel: 'delegate:web_browse', turn_id: 23, working: true }, pages: [fares],
    }));
    const browse = rowNamed(w.el, 'Pricing the fast ferry');
    backend.holding = true;
    browse.click();
    await flushPromises();
    expect(isLoading(detailOf(browse))).toBe(true);

    serve(call(9701, 'web_browse', 'Pricing the fast ferry', params, {
      delegate: { channel: 'delegate:web_browse', turn_id: 23, working: false }, pages: [fares, fast],
    }));
    await w.send(subagentFrame('delegate:web_browse', 23, 'completed'));
    expect(backend.reads).toEqual([9701, 9701]);
    releaseHeld();
    backend.holding = false;
    await flushPromises();

    expect(pages(detailOf(browse))).toEqual([
      ['Ferry fares', 'https://ferries.example/fares'],
      ['Fast ferry', 'https://fastferry.example/'],
    ]);
    expect(backend.reads).toEqual([9701, 9701]);
  });

  it('a call whose subagent had already ended when its row was first opened is read once', async () => {
    const w = await makeWorld();
    const ended = { channel: 'delegate:web_browse', turn_id: 22, working: false };
    await w.settled(call(9601, 'web_browse', 'Checking the return ferry', { instructions: 'Find the last ferry back' }, {
      delegate: ended, pages: [{ title: 'Return times', url: 'https://ferries.example/return' }],
    }));
    const browse = rowNamed(w.el, 'Checking the return ferry');
    expect(pages(await open(browse))).toEqual([['Return times', 'https://ferries.example/return']]);

    await w.send(subagentFrame('delegate:web_browse', 22, 'completed'));
    browse.click();
    await nextTick();
    expect(pages(await open(browse))).toEqual([['Return times', 'https://ferries.example/return']]);
    expect(backend.reads).toEqual([9601]);
  });

  it('a chat subagent\'s call opened while its subagent works, whose end the dropped socket lost, is read again once its exchange is drawn again saying the subagent ended, and is read no more after', async () => {
    const w = await makeWorld();
    const { clearDelegateFeeds } = await import('../../utils/liveActTrail');
    const params = { instructions: 'Find the ferry to Comino' };
    const fares = { title: 'Ferry fares', url: 'https://ferries.example/fares' };
    const comino = { title: 'Comino crossing', url: 'https://ferries.example/comino' };
    await w.settled(call(9801, 'web_browse', 'Finding the Comino ferry', params, {
      delegate: { channel: 'delegate:web_browse', turn_id: 24, working: true }, pages: [fares],
    }));
    expect(pages(await open(rowNamed(w.el, 'Finding the Comino ferry')))).toEqual([['Ferry fares', 'https://ferries.example/fares']]);
    await w.send(subagentFrame('delegate:web_browse', 24, 'working'));
    expect(backend.reads).toEqual([9801]);

    clearDelegateFeeds();
    await w.settled(call(9801, 'web_browse', 'Finding the Comino ferry', params, {
      delegate: { channel: 'delegate:web_browse', turn_id: 24, working: false }, pages: [fares, comino],
    }));
    await flushPromises();
    const browse = rowNamed(w.el, 'Finding the Comino ferry');
    expect(browse.getAttribute('aria-expanded')).toBe('true');
    expect(backend.reads).toEqual([9801, 9801]);
    expect(pages(detailOf(browse))).toEqual([
      ['Ferry fares', 'https://ferries.example/fares'],
      ['Comino crossing', 'https://ferries.example/comino'],
    ]);

    browse.click();
    await nextTick();
    expect(pages(await open(browse))).toEqual([
      ['Ferry fares', 'https://ferries.example/fares'],
      ['Comino crossing', 'https://ferries.example/comino'],
    ]);
    expect(backend.reads).toEqual([9801, 9801]);
  });

  it('a read that failed is not tried again when its exchange is drawn again unchanged', async () => {
    const w = await makeWorld();
    const c = call(6802, 'bash', 'Checking the deposit', { command: 'python check_deposit.py' });
    await w.settled(c);
    backend.failing.add(6802);
    vi.spyOn(console, 'error').mockImplementation(() => {});
    await open(rowNamed(w.el, 'Checking the deposit'));
    expect(backend.reads).toEqual([6802]);
    await w.settled(c);
    await flushPromises();
    expect(rowNamed(w.el, 'Checking the deposit').getAttribute('aria-expanded')).toBe('true');
    expect(backend.reads).toEqual([6802]);
  });
});
