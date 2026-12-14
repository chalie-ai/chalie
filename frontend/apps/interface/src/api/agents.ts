import { fetchAllPages } from './pagination';

export type AgentStatus = 'running' | 'done' | 'cancelled' | 'failed';

export interface AgentPlan {
  done: number;
  total: number;
}

export interface Agent {
  agent_id: number;
  spawned_by_channel: string;
  spawned_in_thread: number;
  type: string;
  prompt: string;
  status: AgentStatus;
  response_id: number | null;
  thread_id: number;
  channel: string;
  summary: string;
  plan?: AgentPlan | null;
  model: string | null;
}

export const agents = {
  async active(): Promise<Agent[]> {
    return fetchAllPages<Agent>('/api/agents/all');
  },
};
