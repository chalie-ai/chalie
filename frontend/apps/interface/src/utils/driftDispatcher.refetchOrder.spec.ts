// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { flushPromises } from '@vue/test-utils';
import type { WsPushEvent } from '@chalie/shared';
import type { ConversationMessage, ConversationTurnBlock, DelegateTurnBlock } from '../api/conversation';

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
    id, role, content, timestamp: '2026-01-01 00:00:00', created_at: '2026-01-01T00:00:00Z', turn_id: TURN,
    ...(settled ? { settled: true } : {}),
  };
}

function userBlock(working: boolean, messages: ConversationMessage[]): ConversationTurnBlock {
  return {
    turn_id: TURN, gist: null, preview: messages[0]?.content ?? '', last_activity_at: null,
    working, duration_ms: 0, messages, has_more: false, type: 'user',
    context_size: null,
  };
}

function delegateBlock(working: boolean, messages: ConversationMessage[]): DelegateTurnBlock {
  return {
    turn_id: TURN, gist: null, preview: messages[0]?.content ?? '', last_activity_at: null,
    working, duration_ms: 0, messages, has_more: false, type: null, channel: CH,
    context_size: null,
  };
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
  const { default: TurnView } = await import('../components/conversation/TurnView.vue');
  registerSessionHooks({
    getPanelThreadId: () => null,
    getPanelType: () => 'user',
    setErrorMessage: () => { },
    finishTurn: async () => { },
  });

  const spine = document.body.appendChild(document.createElement('div'));
  const panel = document.body.appendChild(document.createElement('div'));
  turnDom.registerSurface({ id: 'spine', type: 'user', container: spine, component: TurnView });
  turnDom.registerSurface({
    id: 'panel', channel: CH, container: panel, component: TurnView,
    accepts: (id) => id === TURN,
  });
  turnDom.upsertTurnToSurfaces(userBlock(true, [QUESTION]), 'user');
  turnDom.setTurnWorking(TURN, 'user', true);
  turnDom.upsertDelegateTurn(delegateBlock(true, [TASK]));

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

    w.send({ status: 'updated', turn_id: TURN, type: 'user' });
    w.send({ state: 'completed', turn_id: TURN, started_at: STARTED_AT, type: 'user' });
    await flushPromises();
    expect(reads.map((r) => r.url.pathname)).toEqual([`/api/threads/${TURN}`, `/api/threads/${TURN}`]);

    await answer(1, userBlock(false, [QUESTION, reply]));
    expect(thinking(w.spine)).toBeNull();
    await answer(0, userBlock(true, [QUESTION, replyInFlight]));

    expect(w.spine.textContent).toContain('It opens at nine.');
    expect(thinking(w.spine)).toBeNull();
    expect(closingFooter(w.spine)).not.toBeNull();
    expect(w.turnDom.isTurnWorking(TURN, 'user')).toBe(false);
  });
});
