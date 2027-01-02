import { api, useAsksStore } from '@chalie/shared';
import type { Ask, DelegateRef } from '@chalie/shared';
import { useContextSizeStore } from '../stores/contextSize';
import { SUMMARY_FIELDS } from '../utils/toolCatalog';

export interface ConversationAttachment {
  filename: string;
  mime_type: string;
  is_image: boolean;
  url: string;
}

export interface ConversationSegment {
  type: 'text' | 'rich';
  content?: string | null;
  tag?: string | null;
  tool_call_id?: number | null;
  synthesis?: string | null;
  created_at?: string | null;
}

export interface ToolCallChip {
  id: number;
  tool_name: string;
  params: Record<string, unknown> | null;
  summary: string;
  state: 'started' | 'done' | 'error';
  ended_at: string | null;
  delegate: DelegateRef | null;
  video: boolean;
}

export interface ToolCallPage {
  url: string;
  title: string;
}

export interface ToolCallDetail extends ToolCallChip {
  params: Record<string, unknown>;
  result: string | null;
  created_at: string;
  pages: ToolCallPage[];
  card?: Record<string, unknown> | null;
}

export interface ConversationMessage {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  timestamp: string;
  created_at: string;
  attachments?: ConversationAttachment[] | null;
  segments?: ConversationSegment[] | null;
  tool_calls?: ToolCallChip[] | null;
  settled?: boolean | null;
  joined?: boolean | null;
  speaker?: string | null;
  reply_from?: { tool_name: string | null; summary: string | null; kind: 'message' | 'reply' | 'thread' | 'schedule' | 'subagent' | 'outside_agent' } | null;
  voice_state?: 'pending' | 'ready' | 'failed' | null;
  thinking?: { count: number; duration_ms: number; tokens: number } | null;
  plan?: PlanTask[] | null;
}

export interface PlanTask {
  number: number;
  title: string;
  task: string;
  status: 'todo' | 'in_progress' | 'done' | 'cancelled';
}

export interface ConversationThread {
  thread_id: number | null;
  last_activity_at: string | null;
  row_count: number;
  preview: string;
  gist?: string | null;
  type: string;
  context_size: number | null;
}

export interface ConversationQueuedMessage {
  thread_id: number;
  role: string;
  message: string;
  attachments: ConversationAttachment[];
  time: string;
  reply_from?: ConversationMessage['reply_from'];
}

export interface ConversationTurn {
  turn_id: number;
  thread_id: number;
  messages: ConversationMessage[];
}

export interface ThreadBlock {
  thread_id: number;
  gist: string | null;
  preview: string;
  last_activity_at: string | null;
  working: boolean;
  crashed?: boolean;
  crash_note?: string | null;
  cancelled?: boolean;
  archived?: boolean;
  unread?: boolean;
  project_id?: number | null;
  duration_ms: number;
  turns: number[];
  last_row_id: number;
  has_more: boolean;
  type: string;
  channel?: null;
  context_size: number | null;
  model?: string | null;
  questions?: Ask[];
}

export type DelegateThreadBlock = Omit<ThreadBlock, 'type' | 'channel'> & { type: null; channel: string };

export interface TurnStopResult {
  cancelled: true | null;
  reason: 'no_active_turn' | null;
}

interface ListingEnvelope<T> {
  success: true;
  result: T[];
  pagination: { page: number; limit: number; total: number };
}

export interface SingleEnvelope<T> {
  success: true;
  result: T;
}

function rememberContextSizes(
  rows: { type: string | null; thread_id: number | null; context_size: number | null }[],
): void {
  const sizes = useContextSizeStore();
  for (const row of rows) {
    if (row.type == null || row.thread_id == null) continue;
    sizes.set(row.type, row.thread_id, row.context_size ?? null);
  }
}

export const THREAD_PAGE_TURNS = 5;

function pageQuery(before?: number): URLSearchParams {
  const q = new URLSearchParams({ limit: String(THREAD_PAGE_TURNS) });
  if (before != null) q.set('before', String(before));
  return q;
}

export const conversation = {
  threads(
    limit = 20,
    offset?: number,
    query?: string,
    type?: string,
    archived?: boolean,
    project?: number | 'none',
  ): Promise<{ threads: ConversationThread[]; has_more: boolean; threads_returned: number; total: number }> {
    const page = Math.floor((offset ?? 0) / limit) + 1;
    const params = new URLSearchParams({ limit: String(limit), page: String(page) });
    if (query) params.set('q', query);
    if (type) params.set('type', type);
    if (archived !== undefined) params.set('archived', archived ? '1' : '0');
    if (project !== undefined) params.set('project', String(project));
    return api.get<ListingEnvelope<ConversationThread>>(`/api/threads/all?${params.toString()}`).then((body) => {
      const threads = body.result;
      rememberContextSizes(threads);
      const total = body.pagination.total;
      return { threads, has_more: page * limit < total, threads_returned: threads.length, total };
    });
  },

  archive(turnId: number, archived: boolean, type: string): Promise<{ thread_id: number; archived: boolean }> {
    return api
      .post<SingleEnvelope<{ thread_id: number; archived: boolean }>>(
        `/api/threads/archive/${turnId}?type=${encodeURIComponent(type)}`,
        { archived },
      )
      .then((body) => body.result);
  },

  rename(turnId: number, name: string, type: string): Promise<{ thread_id: number; gist: string }> {
    return api
      .post<SingleEnvelope<{ thread_id: number; gist: string }>>(
        `/api/threads/rename/${turnId}?type=${encodeURIComponent(type)}`,
        { name },
      )
      .then((body) => body.result);
  },

  setProject(
    turnId: number,
    projectId: number | null,
    type: string,
  ): Promise<{ thread_id: number; project_id: number | null }> {
    return api
      .post<SingleEnvelope<{ thread_id: number; project_id: number | null }>>(
        `/api/threads/project/${turnId}?type=${encodeURIComponent(type)}`,
        { project_id: projectId },
      )
      .then((body) => body.result);
  },

  deleteThread(turnId: number, type: string): Promise<{ thread_id: number; type: string }> {
    return api
      .del<SingleEnvelope<{ thread_id: number; type: string }>>(
        `/api/threads/delete/${turnId}?type=${encodeURIComponent(type)}`,
      )
      .then((body) => body.result);
  },

  forkThread(
    turnId: number,
    type: string,
  ): Promise<{ id: number; turn_id: number; type: string }> {
    return api
      .post<SingleEnvelope<{ id: number; turn_id: number; type: string }>>(
        `/api/threads/fork/${turnId}?type=${encodeURIComponent(type)}`,
      )
      .then((body) => body.result);
  },

  markThreadRead(turnId: number, type: string): Promise<void> {
    return api
      .post<SingleEnvelope<{ thread_id: number; unread: boolean }>>(
        `/api/threads/read/${turnId}?type=${encodeURIComponent(type)}`,
      )
      .then(() => undefined);
  },

  thread(turnId: number, type?: string, before?: number): Promise<ThreadBlock> {
    const q = pageQuery(before);
    if (type) q.set('type', type);
    return useAsksStore()
      .gather(
        () => api.get<SingleEnvelope<ThreadBlock>>(`/api/threads/${turnId}?${q.toString()}`),
        (body) => body.result.questions ?? [],
      )
      .then((body) => {
        const block = body.result;
        rememberContextSizes([block]);
        return block;
      });
  },

  queue(type: string): Promise<ConversationQueuedMessage[]> {
    return api
      .get<SingleEnvelope<{ messages: ConversationQueuedMessage[] }>>(`/api/threads/queue?type=${encodeURIComponent(type)}`)
      .then((body) => body.result.messages);
  },

  editQueuedMessage(
    turnId: number,
    message: string,
    type: string,
  ): Promise<{ thread_id: number; message: string }> {
    return api
      .post<SingleEnvelope<{ thread_id: number; message: string }>>(
        `/api/threads/edit/${turnId}?type=${encodeURIComponent(type)}`,
        { message },
      )
      .then((body) => body.result);
  },

  toolCall(id: number): Promise<ToolCallDetail> {
    return api.get<SingleEnvelope<ToolCallDetail>>(`/api/tool-calls/${id}`).then((body) => body.result);
  },

  turn(id: number): Promise<ConversationTurn> {
    return api
      .get<SingleEnvelope<ConversationTurn>>(`/api/turns/${id}?fields=${SUMMARY_FIELDS.join(',')}`)
      .then((body) => body.result);
  },

  thinking(id: string): Promise<string[]> {
    return api
      .get<SingleEnvelope<{ transcript_id: number; traces: string[] }>>(`/api/thinking/${id}`)
      .then((body) => body.result.traces);
  },

  delegateThread(turnId: number, channel: string, before?: number): Promise<DelegateThreadBlock> {
    const q = pageQuery(before);
    q.set('channel', channel);
    return api
      .get<SingleEnvelope<DelegateThreadBlock>>(`/api/threads/${turnId}?${q.toString()}`)
      .then((body) => {
        const block = body.result;
        if (block.channel !== channel) {
          throw new Error(`delegate turn ${turnId} was read on ${channel} but came back on ${block.channel}`);
        }
        return block;
      });
  },

  stop(target: number | DelegateRef, type?: string): Promise<TurnStopResult> {
    const [turnId, params] =
      typeof target === 'number'
        ? [target, type ? `?type=${encodeURIComponent(type)}` : '']
        : [target.thread_id, `?channel=${encodeURIComponent(target.channel)}`];
    return api.del<SingleEnvelope<TurnStopResult>>(`/api/threads/${turnId}${params}`).then((body) => {
      const ack = body.result;
      if (ack?.cancelled !== true && ack?.reason !== 'no_active_turn') {
        throw new Error(`stop of turn ${turnId} got an unrecognised ack: ${JSON.stringify(body)}`);
      }
      return ack;
    });
  },

  batch(turnIds: number[], type?: string): Promise<{ blocks: ThreadBlock[] }> {
    const q = pageQuery();
    for (const id of turnIds) q.append('id[]', String(id));
    if (type) q.set('type', type);
    return useAsksStore()
      .gather(
        () => api.get<SingleEnvelope<{ blocks: ThreadBlock[] }>>(`/api/threads/batch?${q.toString()}`),
        (body) => body.result.blocks.flatMap((block) => block.questions ?? []),
      )
      .then((body) => {
        const { blocks } = body.result;
        rememberContextSizes(blocks);
        return { blocks };
      });
  },
};
