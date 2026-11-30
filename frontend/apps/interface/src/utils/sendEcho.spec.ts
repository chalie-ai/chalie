// @vitest-environment happy-dom
/**
 * sendEcho — feature spec for the optimistic "I just sent this" preview.
 *
 * Real DOM (happy-dom), real turnDom surface registry, and the REAL
 * UserBubble.vue rendered via Vue's actual render()/createVNode — nothing
 * mocked. `turnDom` is imported fresh alongside `sendEcho` on every test
 * (both carry module-level singletons: the surface registry + `_turnLandedHook`
 * in turnDom, the `_echoes` map + `_registered` flag in sendEcho) so no state
 * leaks between tests, mirroring turnDom.spec.ts's and cancelReconcile.spec.ts's
 * own `vi.resetModules()` + fresh-import pattern.
 */
import { describe, expect, it, vi } from 'vitest';
import { h } from 'vue';
import type { Component } from 'vue';
import type { ConversationTurnBlock } from '../api/conversation';

// A minimal render-function stub standing in for a turn's real render
// component (TurnView) — same pattern as turnDom.spec.ts. Only
// used to simulate turns already landed on a surface; the echo itself always
// renders the REAL UserBubble.vue.
const StubComponent: Component = {
  props: ['block', 'type'],
  render(this: { block: ConversationTurnBlock; type: string }) {
    return h(
      'div',
      { 'data-turn-id': this.block.turn_id, 'data-type': this.type },
      `stub-${this.block.turn_id}`,
    );
  },
};

function block(turnId: number, messageIds: number[]): ConversationTurnBlock {
  return {
    turn_id: turnId,
    gist: null,
    preview: `turn ${turnId}`,
    last_activity_at: null,
    working: false,
    duration_ms: 0,
    type: 'user',
    messages: messageIds.map((id) => ({
      id: String(id),
      role: 'user',
      content: `msg ${id}`,
      timestamp: '2026-01-01 00:00:00',
      day: '2026-01-01',
      created_at: '2026-01-01T00:00:00Z',
      turn_id: turnId,
    })),
  };
}

async function fresh() {
  vi.resetModules();
  const turnDom = await import('./turnDom');
  const sendEcho = await import('./sendEcho');
  return { turnDom, sendEcho };
}

/** Registers a thread panel's surface for one thread, the way ThreadPanel.vue does. */
function panel(turnDom: typeof import('./turnDom'), turnId: number): HTMLElement {
  const container = document.body.appendChild(document.createElement('div'));
  turnDom.registerSurface({
    id: `thread-panel-${turnId}`,
    type: 'user',
    container,
    component: StubComponent,
    accepts: (id) => id === turnId,
  });
  return container;
}

describe('mountSendEcho — container resolution', () => {
  it('mounts into the thread panel for its thread, rendering the text with no turn-identity attributes', async () => {
    const { turnDom, sendEcho } = await fresh();
    const container = panel(turnDom, 42);

    sendEcho.mountSendEcho('hello from me', 42, 'user');

    const host = container.querySelector<HTMLElement>('[data-send-echo]');
    expect(host).not.toBeNull();
    expect(host!.textContent).toContain('hello from me');

    // DOM-contract safety: a stray turn-identity attribute on the echo would
    // make it indistinguishable from a real rendered turn to code that scans
    // the surface (getTurnEl, isAnyTurnWorking, etc).
    expect(host!.hasAttribute('data-turn-id')).toBe(false);
    expect(host!.hasAttribute('data-type')).toBe(false);
    expect(host!.hasAttribute('data-working')).toBe(false);
    expect(host!.querySelector('[data-turn-id]')).toBeNull();
    expect(host!.querySelector('[data-type]')).toBeNull();
    expect(host!.querySelector('[data-working]')).toBeNull();

    container.remove();
  });

  it('never mounts on the thread list, which accepts every turn, only on the thread panel', async () => {
    const { turnDom, sendEcho } = await fresh();
    const listContainer = document.body.appendChild(document.createElement('div'));
    turnDom.registerSurface({
      id: turnDom.THREAD_LIST_SURFACE_ID,
      type: 'user',
      container: listContainer,
      component: StubComponent,
    });
    const panelContainer = panel(turnDom, 42);

    sendEcho.mountSendEcho('a reply', 42, 'user');

    expect(listContainer.querySelector('[data-send-echo]')).toBeNull();
    const host = panelContainer.querySelector<HTMLElement>('[data-send-echo]');
    expect(host).not.toBeNull();
    expect(host!.textContent).toContain('a reply');

    listContainer.remove();
    panelContainer.remove();
  });
});

describe('mountSendEcho — attachments render on the echo itself', () => {
  it('paints the attachment chips at mount, so a sent file is named on the FIRST frame rather than only after the refetch redraws the bubble', async () => {
    const { turnDom, sendEcho } = await fresh();
    const container = panel(turnDom, 42);

    sendEcho.mountSendEcho('here are the files', 42, 'user', [
      new File(['x'], 'holiday-snap.png', { type: 'image/png' }),
      new File(['y'], 'invoice.pdf', { type: 'application/pdf' }),
    ]);

    const host = container.querySelector<HTMLElement>('[data-send-echo]');
    expect(host!.textContent).toContain('holiday-snap.png');
    expect(host!.textContent).toContain('invoice.pdf');

    container.remove();
  });

  it("renders a file-only send as its chips alone — never the raw '[File attached]' placeholder, which UserBubble only suppresses while attachments are present", async () => {
    const { turnDom, sendEcho } = await fresh();
    const container = panel(turnDom, 42);

    // Mirrors session.sendMessage's `text || FILE_PLACEHOLDER` for a send that
    // carries files and no typed text.
    sendEcho.mountSendEcho('[File attached]', 42, 'user', [
      new File(['x'], 'scan.jpg', { type: 'image/jpeg' }),
    ]);

    const host = container.querySelector<HTMLElement>('[data-send-echo]');
    expect(host!.textContent).toContain('scan.jpg');
    expect(host!.textContent).not.toContain('[File attached]');

    container.remove();
  });

  it('renders no attachment list for a text-only send', async () => {
    const { turnDom, sendEcho } = await fresh();
    const container = panel(turnDom, 42);

    sendEcho.mountSendEcho('just text', 42, 'user');

    const host = container.querySelector<HTMLElement>('[data-send-echo]');
    expect(host!.querySelector('.user-attachments')).toBeNull();

    container.remove();
  });
});

describe('mountSendEcho — remount', () => {
  it('replaces the existing echo on the same thread rather than stacking a second one', async () => {
    const { turnDom, sendEcho } = await fresh();
    const container = panel(turnDom, 42);

    sendEcho.mountSendEcho('first draft', 42, 'user');
    sendEcho.mountSendEcho('second draft', 42, 'user');

    const hosts = container.querySelectorAll('[data-send-echo]');
    expect(hosts.length).toBe(1);
    expect(hosts[0].textContent).toContain('second draft');
    expect(hosts[0].textContent).not.toContain('first draft');

    container.remove();
  });
});

describe('mountSendEcho — cleared by its own thread\'s turn landing', () => {
  it('a reply landing on the thread panel it was echoed into clears the echo; another thread landing does not', async () => {
    const { turnDom, sendEcho } = await fresh();
    const container = panel(turnDom, 77);
    const other = panel(turnDom, 78);

    sendEcho.mountSendEcho('a reply', 77, 'user');
    expect(container.querySelector('[data-send-echo="user:77"]')).not.toBeNull();

    // A different thread's content lands — this echo stands in for thread 77 only.
    turnDom.upsertTurnToSurfaces(block(78, [780]), 'user');
    expect(container.querySelector('[data-send-echo="user:77"]')).not.toBeNull();

    // The reply's real content lands — its first-ever mount into this surface.
    turnDom.upsertTurnToSurfaces(block(77, [770]), 'user');
    expect(container.querySelector('[data-send-echo="user:77"]')).toBeNull();

    container.remove();
    other.remove();
  });
});

describe('mountSendEcho — survives a version-rejected (stale) upsert of its own turn', () => {
  it('a strictly-stale re-upsert of the echoed turn does not clear the echo; an equal-or-higher version does', async () => {
    const { turnDom, sendEcho } = await fresh();
    const panelContainer = document.body.appendChild(document.createElement('div'));
    turnDom.registerSurface({
      id: 'thread-panel-88',
      type: 'user',
      container: panelContainer,
      component: StubComponent,
      accepts: (turnId) => turnId === 88,
    });

    // Turn 88 already rendered at version 880 BEFORE the echo mounts — later
    // upserts of it are refetches, not the send this echo stands in for.
    turnDom.upsertTurnToSurfaces(block(88, [880]), 'user');

    sendEcho.mountSendEcho('another reply', 88, 'user');
    expect(panelContainer.querySelector('[data-send-echo="user:88"]')).not.toBeNull();

    // Strictly-stale (version 5 < already-rendered 880) — every surface
    // rejects it, so `upsertTurnToSurfaces` never fires the land hook, and
    // the echo must survive: clearing it here would blank the echoed text
    // for content the DOM never actually received.
    turnDom.upsertTurnToSurfaces(block(88, [5]), 'user');
    expect(panelContainer.querySelector('[data-send-echo="user:88"]')).not.toBeNull();

    // An equal-or-higher version (881 >= 880) applies — the hook fires and
    // the echo is finally cleared.
    turnDom.upsertTurnToSurfaces(block(88, [880, 881]), 'user');
    expect(panelContainer.querySelector('[data-send-echo="user:88"]')).toBeNull();

    panelContainer.remove();
  });
});

describe('clearSendEcho', () => {
  it('removes the echo node entirely, leaving no orphan host in the container (interrupt/failure path)', async () => {
    const { turnDom, sendEcho } = await fresh();
    const container = panel(turnDom, 42);

    sendEcho.mountSendEcho('interrupted send', 42, 'user');
    expect(container.children.length).toBe(1);

    sendEcho.clearSendEcho(42, 'user');

    expect(container.children.length).toBe(0);
    expect(container.querySelector('[data-send-echo]')).toBeNull();

    container.remove();
  });
});

describe('mountSendEcho — no registered surface for the scope', () => {
  it('is a silent no-op: no throw, no stray DOM, for a thread no panel holds', async () => {
    const { sendEcho } = await fresh();

    expect(() => sendEcho.mountSendEcho('nobody home', 42, 'user')).not.toThrow();
    expect(document.querySelector('[data-send-echo]')).toBeNull();
  });
});
