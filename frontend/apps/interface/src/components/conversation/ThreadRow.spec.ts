// @vitest-environment happy-dom
/**
 * A thread's row on the thread list — feature spec.
 *
 * Each thread shows as one collapsed row: its label (its opening words until
 * the label lands), the opening line, the time, and a dot that says whether
 * it is working, waiting on the person, finished unseen, or settled. A click,
 * Enter or Space opens it; its archive control archives or restores it
 * without opening it. The row listens for nothing: working and done live
 * on its own root, where the render contract stamps and flips them in place,
 * and the stylesheet reads them.
 *
 * Real throughout: the turnDom surface registry rendering ThreadRow into an
 * attached container, the real Pinia session and asks stores, and the
 * stylesheets the app loads, so the dot is read as the reader sees it.
 * happy-dom keeps an element's first style read even after an ancestor's
 * attribute changes, so each state is set before its dot is read.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import { createPinia, setActivePinia } from 'pinia';
import { ConfigType, useAsksStore } from '@chalie/shared';
import '@chalie/shared/styles/main.scss';
import '../../styles/conversation.scss';
import type { ConversationTurnBlock } from '../../api/conversation';
import { useSessionStore } from '../../stores/session';
import {
  registerSurface,
  setTurnDone,
  setTurnWorking,
  unregisterSurface,
  upsertTurnToSurfaces,
} from '../../utils/turnDom';
import ThreadRow from './ThreadRow.vue';

const SURFACE = 'thread-row-spec';

/** A settled thread: the person's question and Chalie's answer. */
function thread(turnId: number, gist: string | null = 'Museum hours'): ConversationTurnBlock {
  const at = '10:00';
  const msg = { timestamp: at, day: '2026-11-01', created_at: '2026-11-01 10:00:00', turn_id: turnId };
  return {
    turn_id: turnId, gist, preview: 'when does it open?', last_activity_at: '2026-11-01 10:00:00',
    working: false, duration_ms: 1000, type: ConfigType.USER,
    messages: [
      { ...msg, id: `${turnId}0`, role: 'user', content: 'when does it open?' },
      { ...msg, id: `${turnId}1`, role: 'assistant', content: 'At nine.', settled: true },
    ],
  };
}

let container: HTMLElement;

beforeEach(() => {
  setActivePinia(createPinia());
  container = document.createElement('div');
  document.body.appendChild(container);
  registerSurface({ id: SURFACE, type: ConfigType.USER, container, component: ThreadRow });
});

afterEach(() => {
  unregisterSurface(SURFACE);
  container.remove();
  vi.restoreAllMocks();
});

function rowOf(turnId: number): HTMLElement {
  const row = container.querySelector<HTMLElement>(`.thread-row[data-turn-id="${turnId}"]`);
  if (!row) throw new Error(`thread ${turnId} shows no row`);
  return row;
}

function part(turnId: number, name: string): string {
  return rowOf(turnId).querySelector(`.thread-row__${name}`)?.textContent?.trim() ?? '';
}

/** What the reader sees of a row's dot: its fill, its ring, and whether it pulses. */
function looks(turnId: number): { fill: string; ring: string; pulse: string } {
  const dot = rowOf(turnId).querySelector<HTMLElement>('.thread-row__dot');
  if (!dot) throw new Error(`thread ${turnId} shows no dot`);
  const style = getComputedStyle(dot);
  return { fill: style.backgroundColor, ring: style.borderTopWidth, pulse: style.animation };
}

describe("a thread's row", () => {
  it('shows its label, its opening line and the time, and nothing of the answer', () => {
    upsertTurnToSurfaces(thread(301), ConfigType.USER);

    expect(part(301, 'title')).toBe('Museum hours');
    expect(part(301, 'snippet')).toBe('when does it open?');
    expect(part(301, 'time')).toBe('10:00');
    expect(rowOf(301).textContent).not.toContain('At nine.');
    expect(rowOf(301).getAttribute('aria-label')).toBe('Museum hours');
  });

  it('is titled by its opening words until its label lands', () => {
    upsertTurnToSurfaces(thread(302, null), ConfigType.USER);
    expect(part(302, 'title')).toBe('when does it open?');

    upsertTurnToSurfaces(thread(302, 'Museum hours'), ConfigType.USER);
    expect(part(302, 'title')).toBe('Museum hours');
  });

  it("falls back to Chalie's first reply for its line when the thread has no message from the person", () => {
    const note = thread(303, null);
    note.preview = '';
    note.messages = note.messages.filter((m) => m.role === 'assistant');

    upsertTurnToSurfaces(note, ConfigType.USER);

    expect(part(303, 'snippet')).toBe('At nine.');
    expect(part(303, 'title')).toBe('Conversation');
  });

  it('opens its thread on a click, on Enter and on Space', () => {
    const session = useSessionStore();
    const opened = vi.spyOn(session, 'openThreadPanel');
    for (const id of [311, 312, 313]) upsertTurnToSurfaces(thread(id), ConfigType.USER);

    rowOf(311).click();
    rowOf(312).dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    rowOf(313).dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true }));

    expect(opened.mock.calls).toEqual([[311, ConfigType.USER], [312, ConfigType.USER], [313, ConfigType.USER]]);
  });

  it('archives an active thread and restores an archived one from its own control, without opening either', () => {
    const session = useSessionStore();
    const opened = vi.spyOn(session, 'openThreadPanel');
    const filed = vi.spyOn(session, 'setThreadArchived').mockResolvedValue(undefined);
    upsertTurnToSurfaces(thread(341), ConfigType.USER);
    upsertTurnToSurfaces({ ...thread(342), archived: true }, ConfigType.USER);
    const control = (id: number): HTMLButtonElement => {
      const found = rowOf(id).querySelector<HTMLButtonElement>('.archive-btn');
      if (!found) throw new Error(`thread ${id} shows no archive control`);
      return found;
    };

    expect([control(341).getAttribute('aria-label'), control(341).title]).toEqual(['Archive thread', 'Archive']);
    expect([control(342).getAttribute('aria-label'), control(342).title]).toEqual(['Restore thread', 'Restore']);

    control(341).click();
    control(342).click();
    // A browser turns Enter and Space on a button into its click; the row
    // must not take those keys as its own and open.
    control(341).dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    control(342).dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true }));

    expect(filed.mock.calls).toEqual([[341, ConfigType.USER, true], [342, ConfigType.USER, false]]);
    expect(opened).not.toHaveBeenCalled();
  });

  it('registers no document listener when it renders, so a settled row carries none', () => {
    const listen = vi.spyOn(document, 'addEventListener');

    upsertTurnToSurfaces(thread(321), ConfigType.USER);

    expect(rowOf(321).isConnected).toBe(true);
    expect(listen.mock.calls.map(([name]) => name)).toEqual([]);
  });

  it('shows settled, working, unseen and waiting on its dot, flipped in place, working winning over unseen and waiting over both', async () => {
    const tokens = getComputedStyle(document.documentElement);
    const token = (name: string): string => tokens.getPropertyValue(name).trim();
    const asks = useAsksStore();
    const states = [
      { turnId: 331, working: false, done: false, ask: false },
      { turnId: 332, working: true, done: false, ask: false },
      { turnId: 333, working: false, done: true, ask: false },
      { turnId: 334, working: true, done: true, ask: false },
      { turnId: 335, working: true, done: false, ask: true },
    ];

    const seen: ReturnType<typeof looks>[] = [];
    for (const { turnId, working, done, ask } of states) {
      upsertTurnToSurfaces(thread(turnId), ConfigType.USER);
      const row = rowOf(turnId);
      if (working) setTurnWorking(turnId, ConfigType.USER, true);
      if (done) setTurnDone(turnId, ConfigType.USER, true);
      if (ask) {
        asks.enqueue({
          ask_id: `ask-${turnId}`, kind: 'permission', asked_at: '',
          data: { action_id: 'bash.run', summary: '', origin: { type: ConfigType.USER, turn_id: turnId } },
        });
      }
      await nextTick();
      // Flipped in place: the row the thread rendered is still the one on the page.
      expect(rowOf(turnId)).toBe(row);
      seen.push(looks(turnId));
    }

    const pulsing = 'working 1.4s ease-in-out infinite';
    expect(seen).toEqual([
      { fill: 'transparent', ring: '1.5px', pulse: '' },
      { fill: token('--pink'), ring: '0px', pulse: pulsing },
      { fill: token('--text'), ring: '0px', pulse: '' },
      { fill: token('--pink'), ring: '0px', pulse: pulsing },
      { fill: token('--ask'), ring: '0px', pulse: 'none' },
    ]);
    expect(part(335, 'status')).toBe('needs you');
    expect(part(332, 'status')).toBe('');
  });
});
