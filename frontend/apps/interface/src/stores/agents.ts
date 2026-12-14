import { defineStore } from 'pinia';
import { agents as agentsApi } from '../api';
import type { Agent } from '../api/agents';

let refreshSeq = 0;

let framedSinceRead: Map<number, Agent> | null = null;

function place(byId: Map<number, Agent>, agent: Agent): void {
  if (agent.status === 'running') byId.set(agent.agent_id, agent);
  else byId.delete(agent.agent_id);
}

export const useAgentsStore = defineStore('agents', {
  state: () => ({
    byId: new Map<number, Agent>(),
    isOpen: false,
  }),

  getters: {
    active(state): Agent[] {
      return [...state.byId.values()].sort((a, b) => a.agent_id - b.agent_id);
    },
  },

  actions: {
    open(): void {
      this.isOpen = true;
    },

    close(): void {
      this.isOpen = false;
    },

    apply(agent: Agent): void {
      framedSinceRead?.set(agent.agent_id, agent);
      place(this.byId, agent);
    },

    async refresh(): Promise<void> {
      const seq = ++refreshSeq;
      const framed = new Map<number, Agent>();
      framedSinceRead = framed;
      let rows: Agent[];
      try {
        rows = await agentsApi.active();
      } catch (err) {
        console.warn('[agents] active agents fetch failed:', err);
        if (seq === refreshSeq) framedSinceRead = null;
        return;
      }
      if (seq !== refreshSeq) return;
      framedSinceRead = null;
      const byId = new Map(rows.map((agent) => [agent.agent_id, agent]));
      for (const agent of framed.values()) place(byId, agent);
      this.byId = byId;
    },
  },
});
