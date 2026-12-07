import { api, useAsksStore } from '@chalie/shared';
import type { Ask, DelegateRef } from '@chalie/shared';
import { useContextSizeStore } from '../stores/contextSize';

/** A single attachment served from /api/files/preview/<path> (URL is backend-provided). */
export interface ConversationAttachment {
  filename: string;
  mime_type: string;
  is_image: boolean;
  url: string;
}

/** A rich-media or plain-text content segment inside an assistant turn. */
export interface ConversationSegment {
  type: 'text' | 'rich';
  content?: string | null;
  tag?: string | null;
  payload?: Record<string, unknown> | null;
  synthesis?: string | null;
  created_at?: string | null;
}

/** One tool call's chip (see ConversationMessage.tool_calls). `delegate` names
 *  the delegate turn the call spawned, once that turn wrote a transcript. */
export interface ToolCallChip {
  id: number;
  tool_name: string;
  params: Record<string, unknown> | null;
  summary: string;
  state: 'started' | 'done' | 'error';
  ended_at: string | null;
  delegate: DelegateRef | null;
}

/** A page a browsing call reached. */
export interface ToolCallPage {
  url: string;
  title: string;
}

/** One tool call read on its own (GET /api/tool-calls/<id>). `result` is the text the model read back. */
export interface ToolCallDetail extends ToolCallChip {
  params: Record<string, unknown>;
  result: string | null;
  created_at: string;
  pages: ToolCallPage[];
}

/** One row inside a turn block (see ConversationTurnBlock.messages). */
export interface ConversationMessage {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  timestamp: string;
  created_at: string;
  turn_id: number | null;
  attachments?: ConversationAttachment[] | null;
  segments?: ConversationSegment[] | null;
  tool_calls?: ToolCallChip[] | null;
  settled?: boolean | null;
  joined?: boolean | null;
  speaker?: string | null;
  reply_from?: { tool_name: string | null; summary: string | null; kind: 'message' | 'reply' | 'thread' } | null;
  voice_state?: 'pending' | 'ready' | 'failed' | null;
  thinking?: { traces: string[]; duration_ms: number; tokens: number } | null;
  plan?: PlanTask[] | null;
}

/** One task of a message's plan. `number` is the 1-based task number. */
export interface PlanTask {
  number: number;
  title: string;
  task: string;
  status: 'todo' | 'in_progress' | 'done' | 'cancelled';
}

/** Collapsed thread metadata returned by /api/threads/all. */
export interface ConversationThread {
  turn_id: number | null;
  last_activity_at: string | null;
  row_count: number;
  preview: string;
  gist?: string | null;
  type: string;
  context_size: number | null;
}

/** One row of the backend's message queue (GET /api/threads/queue) - a message sent while its lane was busy. */
export interface ConversationQueuedMessage {
  thread_id: number;
  role: string;
  message: string;
  attachments: ConversationAttachment[];
  time: string;
  reply_from?: ConversationMessage['reply_from'];
}

/** One turn's full block - the shape every single-turn read, batch entry and WS-refetch returns. */
export interface ConversationTurnBlock {
  turn_id: number;
  gist: string | null;
  preview: string;
  last_activity_at: string | null;
  working: boolean;
  crashed?: boolean;
  cancelled?: boolean;
  archived?: boolean;
  unread?: boolean;
  project_id?: number | null;
  duration_ms: number;
  messages: ConversationMessage[];
  type: string;
  channel?: null;
  context_size: number | null;
  questions?: Ask[];
}

export type DelegateTurnBlock = Omit<ConversationTurnBlock, 'type' | 'channel'> & { type: null; channel: string };

/** The stop's ack: `cancelled` when a running turn was stopped, or reason
 *  `no_active_turn` when it had already ended — a quiet ack, not an error. */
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
  rows: { type: string | null; turn_id: number | null; context_size: number | null }[],
): void {
  const sizes = useContextSizeStore();
  for (const row of rows) {
    if (row.type == null || row.turn_id == null) continue;
    sizes.set(row.type, row.turn_id, row.context_size ?? null);
  }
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

  archive(turnId: number, archived: boolean, type: string): Promise<{ turn_id: number; archived: boolean }> {
    return api
      .post<SingleEnvelope<{ turn_id: number; archived: boolean }>>(
        `/api/threads/archive/${turnId}?type=${encodeURIComponent(type)}`,
        { archived },
      )
      .then((body) => body.result);
  },

  rename(turnId: number, name: string, type: string): Promise<{ turn_id: number; gist: string }> {
    return api
      .post<SingleEnvelope<{ turn_id: number; gist: string }>>(
        `/api/threads/rename/${turnId}?type=${encodeURIComponent(type)}`,
        { name },
      )
      .then((body) => body.result);
  },

  setProject(
    turnId: number,
    projectId: number | null,
    type: string,
  ): Promise<{ turn_id: number; project_id: number | null }> {
    return api
      .post<SingleEnvelope<{ turn_id: number; project_id: number | null }>>(
        `/api/threads/project/${turnId}?type=${encodeURIComponent(type)}`,
        { project_id: projectId },
      )
      .then((body) => body.result);
  },

  markThreadRead(turnId: number, type: string): Promise<void> {
    return api
      .post<SingleEnvelope<{ turn_id: number; unread: boolean }>>(
        `/api/threads/read/${turnId}?type=${encodeURIComponent(type)}`,
      )
      .then(() => undefined);
  },

  thread(turnId: number, type?: string): Promise<ConversationTurnBlock> {
    const params = type ? `?type=${encodeURIComponent(type)}` : '';
    return useAsksStore()
      .gather(
        () => api.get<SingleEnvelope<ConversationTurnBlock>>(`/api/threads/${turnId}${params}`),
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
  ): Promise<{ turn_id: number; message: string }> {
    return api
      .post<SingleEnvelope<{ turn_id: number; message: string }>>(
        `/api/threads/edit/${turnId}?type=${encodeURIComponent(type)}`,
        { message },
      )
      .then((body) => body.result);
  },

  toolCall(id: number): Promise<ToolCallDetail> {
    return api.get<SingleEnvelope<ToolCallDetail>>(`/api/tool-calls/${id}`).then((body) => body.result);
  },

  delegateThread(turnId: number, channel: string): Promise<DelegateTurnBlock> {
    return api
      .get<SingleEnvelope<DelegateTurnBlock>>(`/api/threads/${turnId}?channel=${encodeURIComponent(channel)}`)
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
        : [target.turn_id, `?channel=${encodeURIComponent(target.channel)}`];
    return api.del<SingleEnvelope<TurnStopResult>>(`/api/threads/${turnId}${params}`).then((body) => {
      const ack = body.result;
      if (ack?.cancelled !== true && ack?.reason !== 'no_active_turn') {
        throw new Error(`stop of turn ${turnId} got an unrecognised ack: ${JSON.stringify(body)}`);
      }
      return ack;
    });
  },

  batch(turnIds: number[], type?: string): Promise<{ blocks: ConversationTurnBlock[] }> {
    const q = new URLSearchParams();
    for (const id of turnIds) q.append('id[]', String(id));
    if (type) q.set('type', type);
    return useAsksStore()
      .gather(
        () => api.get<SingleEnvelope<{ blocks: ConversationTurnBlock[] }>>(`/api/threads/batch?${q.toString()}`),
        (body) => body.result.blocks.flatMap((block) => block.questions ?? []),
      )
      .then((body) => {
        const { blocks } = body.result;
        rememberContextSizes(blocks);
        return { blocks };
      });
  },
};
