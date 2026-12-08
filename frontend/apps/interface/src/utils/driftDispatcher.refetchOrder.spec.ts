// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { flushPromises } from '@vue/test-utils';
import type { WsPushEvent } from '@chalie/shared';
import type { ConversationMessage, ConversationTurn, DelegateThreadBlock, ThreadBlock } from '../api/conversation';

const reads: Array<{ url: URL; answer: (block: unknown) => void }> = [];

function fakeBackend(input: RequestInfo | URL): Promise<Response> {
  const url = new URL(String(input), 'http://chalie.test');
  return new Promise((resolve) => {
    reads.push({
      url,
      answer: (block) => resolve(new Response(
        JSON.stringify({ success: true, result: block }),
        { status: 200, headers: { 'Content-Type': 'application/json' } },
      )),
    });
  });
}

const TURN = 7;
const CH = 'delegate:web_search';
const STARTED_AT = '2026-01-01T00:00:00Z';

function msg(id: string, role: ConversationMessage['role'], content: string, settled = false): ConversationMessage {
  return {
    id, role, content, timestamp: '2026-01-01 00:00:00', created_at: '2026-01-01T00:00:00Z',
    ...(settled ? { settled: true } : {}),
  };
}

function userBlock(working: boolean, lastRowId: number): ThreadBlock {
  return {
    thread_id: TURN, gist: null, preview: '', last_activity_at: null,
    working, duration_ms: 0, turns: [70], last_row_id: lastRowId, has_more: false, type: 'user',
    context_size: null,
  };
}

function delegateBlock(working: boolean): DelegateThreadBlock {
  return {
    thread_id: TURN, gist: null, preview: '', last_activity_at: null,
    working, duration_ms: 0, turns: [80], last_row_id: 80, has_more: false, type: null, channel: CH,
    context_size: null,
  };
}

function turn(turnId: number, messages: ConversationMessage[]): ConversationTurn {
  return { turn_id: turnId, thread_id: TURN, messages };
}

const QUESTION = msg('70', 'user', 'When does the museum open?');
const TASK = msg('80', 'user', 'Look up the museum opening hours');

function frame(data: Record<string, unknown>): WsPushEvent {
  return data as unknown as WsPushEvent;
}

let current: { teardown: () => void } | null = null;

async function makeWorld() {
  vi.resetModules();
  reads.length = 0;
  vi.stubGlobal('fetch', fakeBackend);
  const { createPinia, setActivePinia } = await import('pinia');
  setActivePinia(createPinia());
  const turnDom = await import('./turnDom');
  const liveActTrail = await import('./liveActTrail');
  const { dispatchDrift, registerSessionHooks } = await import('./driftDispatcher');
  const { default: ThreadView } = await import('../components/conversation/ThreadView.vue');
  registerSessionHooks({
    getPanelThreadId: () => null,
    getPanelType: () => 'user',
    setErrorMessage: () => { },
    finishTurn: async () => { },
  });

  const spine = document.body.appendChild(document.createElement('div'));
  const panel = document.body.appendChild(document.createElement('div'));
  turnDom.registerSurface({ id: 'spine', type: 'user', container: spine, component: ThreadView });
  turnDom.registerSurface({
    id: 'panel', channel: CH, container: panel, component: ThreadView,
    accepts: (id) => id === TURN,
  });
  turnDom.upsertTurnToSurfaces(userBlock(true, 70), 'user');
  turnDom.setTurnWorking(TURN, 'user', true);
  turnDom.upsertDelegateTurn(delegateBlock(true));
  await flushPromises();
  reads[0]!.answer(turn(70, [QUESTION]));
  reads[1]!.answer(turn(80, [TASK]));
  await flushPromises();

  const world = {
    turnDom,
    spine,
    panel,
    send: (data: Record<string, unknown>) => dispatchDrift(frame(data)),
    teardown: () => {
      for (const el of [spine, panel]) turnDom.clearSurfaceContainer(el);
      for (const feed of ['user', CH]) liveActTrail.clearAll(feed);
      document.body.innerHTML = '';
    },
  };
  current = world;
  return world;
}

async function answer(index: number, block: unknown): Promise<void> {
  reads[index]!.answer(block);
  await flushPromises();
}

const thinking = (el: HTMLElement) => el.querySelector('.activity');
const closingFooter = (el: HTMLElement) => el.querySelector('.speech-form__timestamp');

afterEach(() => {
  current?.teardown();
  current = null;
  vi.unstubAllGlobals();
});

describe('a refetch that answers after the settle cannot repaint the turn as running', () => {
  it('completed: the "updated" read answering last with working:true at the same version leaves the turn settled', async () => {
    // Bug reported on 2026-10-05: a slow earlier read of a finished turn repainted it as still running, bringing back thinking, hiding the closing footer and keeping sends blocked
    const w = await makeWorld();
    const replyInFlight = msg('71', 'assistant', 'It opens at nine.');
    const reply = msg('71', 'assistant', 'It opens at nine.', true);
    expect(thinking(w.spine)).not.toBeNull();

    w.send({ status: 'updated', thread_id: TURN, turn_id: 70, type: 'user' });
    w.send({ state: 'completed', thread_id: TURN, turn_id: 70, started_at: STARTED_AT, type: 'user' });
    await flushPromises();
    expect(reads.slice(2).map((r) => r.url.pathname)).toEqual(['/api/turns/70', '/api/turns/70', `/api/threads/${TURN}`]);

    await answer(4, userBlock(false, 71));
    await answer(3, turn(70, [QUESTION, reply]));
    expect(thinking(w.spine)).toBeNull();
    await answer(2, turn(70, [QUESTION, replyInFlight]));

    expect(w.spine.textContent).toContain('It opens at nine.');
    expect(thinking(w.spine)).toBeNull();
    expect(closingFooter(w.spine)).not.toBeNull();
    expect(w.turnDom.isTurnWorking(TURN, 'user')).toBe(false);
  });
});
