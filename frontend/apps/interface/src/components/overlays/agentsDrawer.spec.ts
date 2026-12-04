// @vitest-environment happy-dom
/**
 * The Activity drawer and its header button — feature spec.
 *
 * The header draws its Activity button — the bot icon, pink — only while a
 * subagent runs or waits for its caller's reply; with none, there is no button
 * at all. The drawer lists those subagents under the title "Agents", oldest
 * first: each row is its type's icon and the one-line summary of the call that
 * started it — its type's plain name when the call has none, never the tool
 * name or a number — then the working dot while it runs, or the word "waiting"
 * while it waits. Picking a row opens its transcript under the row's title and
 * closes the drawer; the drawer closes itself once the last row clears.
 *
 * Each `agent_changed` frame is driven through the real dispatcher
 * (`dispatchDrift`), the entry point the WebSocket feeds. Real components
 * (PresenceBar, AgentsDrawer, SideDrawer) and the real Pinia stores; nothing
 * stands in for the backend, so the first read over REST is proven live, not
 * here.
 */
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import type { VueWrapper } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import type { WsPushEvent } from '@chalie/shared';
import PresenceBar from '../layout/PresenceBar.vue';
import AgentsDrawer from './AgentsDrawer.vue';
import { useAgentsStore } from '../../stores/agents';
import { useSessionStore } from '../../stores/session';
import { dispatchDrift } from '../../utils/driftDispatcher';
import type { Agent, AgentStatus } from '../../api/agents';

type Kind = 'subtask' | 'web_search' | 'web_browse' | 'pim' | 'code_agent';

/** One agents row as the server sends it. Its `turn_id` never equals its
 *  `agent_id`, so a row keyed or opened by the wrong one goes red. */
function agent(agentId: number, type: Kind, summary: string, extra: Partial<Agent> = {}): Agent {
  return {
    agent_id: agentId, spawned_by_channel: 'user', spawned_in_turn: 900, type, prompt: `The task for ${summary}`,
    status: 'running', response_id: null, turn_id: agentId + 100, channel: `delegate:${type}:${agentId}`, summary,
    ...extra,
  };
}

const ended = (row: Agent, status: Exclude<AgentStatus, 'running' | 'waiting'>): Agent =>
  ({ ...row, status, response_id: status === 'done' ? 5000 + row.agent_id : null });

/** `row` as its turn left it when that turn ended on a message to its caller. */
const waiting = (row: Agent): Agent => ({ ...row, status: 'waiting', response_id: 5000 + row.agent_id });

/** `row` running again, on the next turn its caller's reply opened. */
const resumed = (row: Agent): Agent => ({ ...row, status: 'running', response_id: null, turn_id: row.turn_id + 1 });

let mounted: VueWrapper[] = [];

beforeEach(() => {
  setActivePinia(createPinia());
  mounted.push(mount(PresenceBar, { attachTo: document.body }));
  mounted.push(mount(AgentsDrawer, { attachTo: document.body }));
});

afterEach(() => {
  for (const w of mounted) w.unmount();
  mounted = [];
  document.body.innerHTML = '';
});

/** One `agent_changed` frame, as the WebSocket delivers it. */
async function send(row: Agent): Promise<void> {
  dispatchDrift({ type: 'agent_changed', agent: row } as unknown as WsPushEvent);
  await flushPromises();
}

const headerButton = (): HTMLButtonElement | null => document.querySelector<HTMLButtonElement>('#taskDrawerBtn');
const drawer = (): HTMLElement => document.querySelector<HTMLElement>('aside[aria-label="Activity"]')!;
const rowButtons = (): HTMLButtonElement[] => [...drawer().querySelectorAll<HTMLButtonElement>('.drawer-row')];

/** The lucide icon an element draws, by its class (`lucide-search`). */
const iconOf = (el: Element | null): string | undefined =>
  el ? [...el.classList].find((k) => /^lucide-(?!icon$).*(?<!-icon)$/.test(k)) : undefined;

/** The drawer's list top to bottom: the section title, then each agent by its
 *  title. */
function layout(): string[] {
  return [...drawer().querySelector('.side-drawer__list')!.children].map((el) => {
    if (el.matches('.agents-drawer__section')) return `# ${el.textContent!.trim()}`;
    if (el.matches('.drawer-row')) return `agent: ${el.querySelector('.drawer-row__label')!.textContent!.trim()}`;
    return `other: ${el.textContent!.trim()}`;
  });
}

/** Each row, in order, as [its title, its type's icon, what stands after it]:
 *  `waiting` when it shows that word, `working` when it shows the working dot.
 *  A row shows exactly one of them. */
function rows(): (string | undefined)[][] {
  return rowButtons().map((r) => {
    const word = r.querySelector('.agents-drawer__status')?.textContent?.trim();
    const dot = r.querySelector('.thread-activity-dot.working') !== null;
    expect(word === undefined ? dot : !dot).toBe(true);
    return [r.querySelector('.drawer-row__label')!.textContent!.trim(), iconOf(r.querySelector('.drawer-row__icon')), word ?? 'working'];
  });
}

async function openDrawer(): Promise<void> {
  headerButton()!.click();
  await flushPromises();
  expect(drawer().classList.contains('hidden')).toBe(false);
}

const isOpen = (): boolean => !drawer().classList.contains('hidden');

const HOURS = agent(11, 'subtask', 'compare museum hours');
const PRICES = agent(12, 'web_search', 'museum prices');

describe("the header's Activity button", () => {
  it('is not drawn while no agent runs', () => {
    expect(headerButton()).toBeNull();
  });

  it('is drawn while any agent runs — the bot icon, pink, titled Activity — and goes once the last one ends, whichever way it ended', async () => {
    await send(HOURS);
    await send(PRICES);
    const button = headerButton()!;
    expect(iconOf(button.querySelector('svg'))).toBe('lucide-bot');
    expect(button.classList.contains('has-activity')).toBe(true);
    expect(button.title).toBe('Activity');
    expect(button.getAttribute('aria-label')).toBe('Activity');

    await send(ended(HOURS, 'done'));
    expect(headerButton()).not.toBeNull();
    await send(ended(PRICES, 'failed'));
    expect(headerButton()).toBeNull();

    const calendar = agent(13, 'pim', 'check my calendar');
    await send(calendar);
    expect(headerButton()).not.toBeNull();
    await send(ended(calendar, 'cancelled'));
    expect(headerButton()).toBeNull();
  });

  it('stays while the only agent waits for a reply', async () => {
    await send(waiting(HOURS));
    expect(headerButton()).not.toBeNull();
  });
});

describe('the Activity drawer', () => {
  it("lists each running agent under Agents, oldest first, as its type's icon and its call's summary", async () => {
    await send(PRICES);
    await send(HOURS);
    await openDrawer();

    expect(layout()).toEqual(['# Agents', 'agent: compare museum hours', 'agent: museum prices']);
    expect(rows()).toEqual([
      ['compare museum hours', 'lucide-bot', 'working'],
      ['museum prices', 'lucide-search', 'working'],
    ]);
  });

  it("titles an agent whose call gave no summary by its type's plain name", async () => {
    await send(agent(21, 'web_browse', ''));
    await send(agent(22, 'pim', '   '));
    await openDrawer();
    expect(rows()).toEqual([
      ['Web browsing', 'lucide-globe', 'working'],
      ['Mail & calendar', 'lucide-mail', 'working'],
    ]);
  });

  it('shows the word "waiting" in place of the working dot while an agent waits, and the dot again once it runs', async () => {
    await send(HOURS);
    await openDrawer();
    await send(waiting(HOURS));
    expect(rows()).toEqual([['compare museum hours', 'lucide-bot', 'waiting']]);
    await send(resumed(waiting(HOURS)));
    expect(rows()).toEqual([['compare museum hours', 'lucide-bot', 'working']]);
  });

  it('updates a listed agent in place from a later frame for it, never as a second row', async () => {
    await send(HOURS);
    await send({ ...HOURS, summary: 'compare museum opening hours' });
    await openDrawer();
    expect(layout()).toEqual(['# Agents', 'agent: compare museum opening hours']);
  });

  it("a pick opens that agent's own transcript under the row's title and closes the drawer", async () => {
    await send(HOURS);
    await send(PRICES);
    await openDrawer();

    rowButtons()[1]!.click();
    await flushPromises();

    const session = useSessionStore();
    expect(session.panelDelegate).toEqual({ channel: PRICES.channel, turn_id: PRICES.turn_id });
    expect(session.panelDelegateTitle).toBe('museum prices');
    expect(isOpen()).toBe(false);
    expect(useAgentsStore().active).toHaveLength(2);
  });

  it('closes itself once the last row clears', async () => {
    await send(HOURS);
    await openDrawer();
    await send(ended(HOURS, 'done'));
    expect(isOpen()).toBe(false);
    expect(headerButton()).toBeNull();
  });
});
