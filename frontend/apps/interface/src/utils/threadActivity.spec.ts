// @vitest-environment happy-dom
/**
 * threadPhase — feature spec for the Scheduler dock's per-turn primitive. It
 * reads straight off the real DOM contract (turnDom's registered surface +
 * setTurnWorking/setTurnDone), no mocks.
 */
import { describe, expect, it, vi } from 'vitest';

async function fresh() {
  vi.resetModules();
  const turnDom = await import('./turnDom');
  const threadActivity = await import('./threadActivity');
  return { turnDom, threadActivity };
}

describe('threadPhase', () => {
  it('is "working" while a live working signal is recorded, regardless of any rendered element', async () => {
    const { turnDom, threadActivity } = await fresh();
    turnDom.setTurnWorking(7, 'user', true);
    expect(threadActivity.threadPhase(7, 'user')).toBe('working');
  });

  it('is "done" from a live-only setTurnDone signal, with no rendered element anywhere', async () => {
    const { turnDom, threadActivity } = await fresh();
    turnDom.setTurnDone(42, 'user', true);
    expect(threadActivity.threadPhase(42, 'user')).toBe('done');
  });

  it('is "done" once working clears and a rendered copy carries data-done', async () => {
    const { turnDom, threadActivity } = await fresh();
    const container = document.body.appendChild(document.createElement('div'));
    turnDom.registerSurface({ id: 'a', type: 'user', container, component: { render: () => null } });
    const el = document.createElement('div');
    el.setAttribute('data-turn-id', '8');
    el.setAttribute('data-type', 'user');
    el.setAttribute('data-done', 'true');
    container.appendChild(el);

    expect(threadActivity.threadPhase(8, 'user')).toBe('done');
    container.remove();
  });

  it('is null when neither working nor done — no activity to report', async () => {
    const { threadActivity } = await fresh();
    expect(threadActivity.threadPhase(999, 'user')).toBeNull();
  });
});
