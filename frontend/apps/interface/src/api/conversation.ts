import { api } from '@chalie/shared';
import type { DelegateRef } from '@chalie/shared';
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
  /**
   * Rich segments only: the tool call's wall-clock moment, ISO-8601 UTC (null
   * when the row carried no usable timestamp). Generic card metadata — a card
   * that needs a time anchor reads it from here rather than from `payload`,
   * which is the tool body the model reads.
   */
  created_at?: string | null;
}

/** One tool call's chip (see ConversationMessage.tool_calls). `delegate` names
 *  the delegate turn the call spawned, once that turn wrote a transcript. */
export interface ToolCallChip {
  /** The tool_calls row id — the same id a live pill is keyed on. */
  id: number;
  tool_name: string;
  /** The arguments the call was made with. */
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

/** One tool call read on its own (GET /api/tool-calls/<id>). `result` is the
 *  text the model read back (empty while the call runs); `pages` lists the
 *  page a browser call reached, or each page a browsing delegate went to. */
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
  /** The row's creation time, ISO-8601 UTC with its offset — lets the chat time one exchange from its user row to its reply row. */
  created_at: string;
  /**
   * The turn this row belongs to — a turn (thread) is many rows (input → steps →
   * synthesis → replies) sharing one `turn_id`; the feed groups by this. Null for
   * legacy rows written before turn tracking existed.
   */
  turn_id: number | null;
  /** Present on user turns when attachments were uploaded. */
  attachments?: ConversationAttachment[] | null;
  /** Present on assistant turns — one or more content segments. */
  segments?: ConversationSegment[] | null;
  /**
   * The chips THIS row anchors — present on WHATEVER row drove the tools: a
   * provider call's own assistant row (empty when that call only asked for
   * tools), or the user input row for calls made before any provider call
   * returned. Each chip carries the ability's persisted `act_summary`
   * plus its persisted lifecycle `state` (started/done/error) + `ended_at`, so a
   * refetched error stays a red pill instead of downgrading to a neutral chip.
   * The refresh path renders them as this row's own tool-call card.
   */
  tool_calls?: ToolCallChip[] | null;
  /**
   * True on the ONE assistant row that closes a turn_execution — the final
   * reply. Only that row is spoken, so it is the only one that carries a
   * speaker button.
   */
  settled?: boolean | null;
  /**
   * True on a user row sent into the turn while it was working — it joined the
   * running exchange instead of opening one. A cancel keeps such a row.
   */
  joined?: boolean | null;
  /**
   * Who wrote this row, when it is not the user — a subtask's first input row
   * carries 'Task from Chalie', and a message Chalie later sent into any
   * running subagent carries 'Message from Chalie'. Absent/null on every other
   * row, a subagent's reply included: that row carries `reply_from` instead.
   */
  speaker?: string | null;
  /**
   * On a subagent's reply landing on the chat, or a message it sent while
   * still working (`kind` 'message', else 'reply'): the subagent's tool and
   * the one-line summary of the call that started it (empty when the call
   * carried none) — plain data the interface words the caption from. Both are
   * null once the call was purged. On a message another of the person's
   * threads sent (`kind` 'thread'), `summary` is that thread's summary.
   * Absent on every other row.
   */
  reply_from?: { tool_name: string | null; summary: string | null; kind: 'message' | 'reply' | 'thread' } | null;
  /**
   * Pre-synthesis outcome for a settled row, as of this fetch: 'ready' (audio
   * stored), 'failed' (gave up after its attempts), or absent/null for a row
   * with no attempt on record — history from before pre-synthesis, whose first
   * press starts the pipeline. Live changes arrive as `voice_transcript` WS
   * frames instead (see stores/voiceTranscripts.ts).
   */
  voice_state?: 'pending' | 'ready' | 'failed' | null;
  /**
   * Chain-of-thought traces stored for this row, as of this fetch. Present
   * only when one or more ``transcript_thinking`` rows anchor to this
   * transcript — absent/null on rows with no thinking rows. Traces are in
   * row order; ``duration_ms`` and ``tokens`` are the sums across all traces
   * anchored to the row.
   */
  thinking?: { traces: string[]; duration_ms: number; tokens: number } | null;
  /**
   * The plan the agent keeps while it works this message, as of this fetch.
   * Present only on a user row that opens a request (never a joined one — its
   * tasks land on the plan it joined) and only once a plan was made —
   * absent/null otherwise. Tasks in task order.
   */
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
  /** Per-thread one-sentence gist (from thread_gist), null when not yet generated. */
  gist?: string | null;
  /**
   * The ConfigType identity (`user`/`scheduled`) this summary was
   * resolved under. turn_id is only unique PER TYPE, so a caller that opens a
   * thread from this list must carry this forward rather than assume `user`.
   */
  type: string;
  /**
   * What this thread's last kept response filled of its context window, as a
   * fraction 0..1 (the `context_size`); null when it has no reading yet. The
   * feed's dock reads it to fill the thread's context ring, so a thread shows
   * its ring before anything is sent into it.
   */
  context_size: number | null;
}

/**
 * One row of the backend's message queue (GET /api/threads/queue) — a message
 * sent while its lane was busy, still waiting for it. A lane is
 * (type, thread_id): thread_id 0 a message that starts a new thread, X a
 * reply into thread X.
 * `role` 'user' is the person, 'schedule' a schedule's fire; any other role
 * is an agent. `reply_from` is
 * set on an agent's waiting reply or message exactly as on the stored row it
 * will become, and absent on the person's own.
 */
export interface ConversationQueuedMessage {
  thread_id: number;
  role: string;
  message: string;
  attachments: ConversationAttachment[];
  time: string;
  reply_from?: ConversationMessage['reply_from'];
}

/**
 * One turn's full block. The single-turn read, every batch entry, and the
 * WS-refetch all return this exact shape (see backend `serialize_turn`): one
 * fetch fully determines a turn's render — its rows plus the collapsed-pill
 * metadata (gist/preview/last activity) and turn-level render state — with no
 * signal memory.
 */
export interface ConversationTurnBlock {
  turn_id: number;
  /** One-sentence gist (thread_gist), null until generated. */
  gist: string | null;
  /** First row's content, clipped — the collapsed-pill preview. */
  preview: string;
  last_activity_at: string | null;
  /** True while one of the turn's runs has not ended, as of this read. */
  working: boolean;
  /**
   * True when the turn's most recent execution ended CRASHED (an unhandled step
   * exception, or a process death the boot sweep stamped). A crash that produced
   * no reply row settles to working:false with no other trace, so this is the
   * only signal the render has to show an "ended unexpectedly" note rather than
   * a bare tool-trace footer. Absent (undefined) on legacy/non-crashed blocks.
   */
  crashed?: boolean;
  /** True when the turn's most recent execution was stopped — drives the
   *  "stopped" note on a subagent's transcript panel. */
  cancelled?: boolean;
  /** True while the thread is archived: hidden from the Active list, still
   *  working. Absent on a delegate block. */
  archived?: boolean;
  /** True while the thread holds a Chalie row newer than the one the person last read — the feed's unread dot. */
  unread?: boolean;
  /** The project the thread is filed under; null is Uncategorised. */
  project_id?: number | null;
  /** Row-span duration in ms (0 for a single-row turn). */
  duration_ms: number;
  messages: ConversationMessage[];
  /**
   * The ConfigType identity (`user`/`scheduled`) this block was
   * resolved under — turn_id is only unique PER TYPE, so a refetch must trust
   * this over whatever type it requested with. Required on the backend DTO,
   * so required here: a missing stamp is a contract violation, not a case to
   * fall back from.
   */
  type: string;
  /** Null on a typed block — only a delegate read (DelegateTurnBlock) sets it. */
  channel?: null;
  /**
   * What this thread's last kept response filled of its context window, as a
   * fraction 0..1 (the `context_size`); null when it has no reading yet. Fed to
   * the context ring, whose every read of a thread — list, batch, expand, WS
   * refetch — therefore carries it.
   */
  context_size: number | null;
}

/**
 * A delegate (subagent) turn's block — the same shape, read by `channel`
 * rather than `type`. A delegate has no ConfigType, so the block carries
 * `type` null and echoes the channel it was read by. Its first `user` row is
 * the task the caller handed over; an empty `messages` means the transcript
 * has expired.
 */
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

/**
 * Seed the context ring's per-thread map from the reading every thread payload
 * carries, so the ring is filled by the reads the UI already makes and not only
 * by the `context_size` frame — a thread opened before any message shows its
 * ring at once. A null (or absent) reading leaves no entry: the thread has no
 * reading to show, which is not the same as a full-to-zero one.
 *
 * A delegate (subagent) block deliberately seeds nothing: the ring reads typed
 * threads, exactly as the drift router drops a delegate channel's
 * `context_size` frame.
 */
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
  /**
   * GET /api/threads/all — collapsed thread metadata for the feed (id +
   * gist/preview/last activity). Returns the `limit` most-recently-active
   * threads; `threads_returned` advances pagination. With `query`, the same
   * getter filters to matching threads (the search overlay's source).
   *
   * `type` (the ProcessorConfig identity) is forwarded to the backend, which
   * resolves it to a transcript channel; defaults to "user" server-side when omitted.
   *
   * The backend uses page/limit pagination; callers pass offset (default 0).
   * We derive `page = floor(offset/limit)+1` and recompute `has_more` from the
   * server-supplied pagination.total so the consumer's shape is unchanged.
   * `archived` true reads the archived threads, false the active ones; left
   * out, both. `project` reads one group: a project id, or 'none' for the
   * uncategorised threads; left out, every thread.
   */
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

  /**
   * POST /api/threads/archive/<turn_id>?type= — archive a thread (`true`) or
   * bring it back (`false`). Archiving only hides it: its work carries on.
   */
  archive(turnId: number, archived: boolean, type: string): Promise<{ turn_id: number; archived: boolean }> {
    return api
      .post<SingleEnvelope<{ turn_id: number; archived: boolean }>>(
        `/api/threads/archive/${turnId}?type=${encodeURIComponent(type)}`,
        { archived },
      )
      .then((body) => body.result);
  },

  /**
   * POST /api/threads/rename/<turn_id>?type= — give a thread a name of the
   * user's own. A name the server will not take (empty, or too long) is a 422.
   */
  rename(turnId: number, name: string, type: string): Promise<{ turn_id: number; gist: string }> {
    return api
      .post<SingleEnvelope<{ turn_id: number; gist: string }>>(
        `/api/threads/rename/${turnId}?type=${encodeURIComponent(type)}`,
        { name },
      )
      .then((body) => body.result);
  },

  /**
   * POST /api/threads/project/<turn_id>?type= — file the thread under a
   * project, or (null) leave it uncategorised. An unknown project id is a 422
   * and an archived thread a 409.
   */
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

  /**
   * POST /api/threads/read/<turn_id>?type= — tell the server the person has
   * read the thread up to its newest row, so its unread dot clears on every
   * device. There is no body: the turn in the path is the whole request.
   */
  markThreadRead(turnId: number, type: string): Promise<void> {
    return api
      .post<SingleEnvelope<{ turn_id: number; unread: boolean }>>(
        `/api/threads/read/${turnId}?type=${encodeURIComponent(type)}`,
      )
      .then(() => undefined);
  },

  /**
   * GET /api/threads/<turn_id> — one turn's full block (expand + WS refetch).
   *
   * `type` is forwarded when supplied; the backend resolves it to a transcript
   * channel and defaults to "user" when omitted.
   */
  thread(turnId: number, type?: string): Promise<ConversationTurnBlock> {
    const params = type ? `?type=${encodeURIComponent(type)}` : '';
    return api.get<SingleEnvelope<ConversationTurnBlock>>(`/api/threads/${turnId}${params}`).then((body) => {
      const block = body.result;
      rememberContextSizes([block]);
      return block;
    });
  },

  /**
   * GET /api/threads/queue?type= — the backend's waiting-message rows for one
   * channel, oldest first. A lane is (type, thread_id): thread_id 0 a message
   * that starts a new thread, X a reply into thread X; `role` 'user' is the person, 'schedule'
   * a schedule's fire, any other role an agent.
   */
  queue(type: string): Promise<ConversationQueuedMessage[]> {
    return api
      .get<SingleEnvelope<{ messages: ConversationQueuedMessage[] }>>(`/api/threads/queue?type=${encodeURIComponent(type)}`)
      .then((body) => body.result.messages);
  },

  /**
   * POST /api/threads/edit/<turn_id>?type= — replace the text of the message the
   * person has waiting on that thread's lane. The waiting row is rewritten in
   * place, so its documents stay attached and the turn the lane opens says the
   * new text. A message the lane already took is a 409, blank text a 400.
   */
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

  /** GET /api/tool-calls/<id> — one tool call with its result (a row's detail). */
  toolCall(id: number): Promise<ToolCallDetail> {
    return api.get<SingleEnvelope<ToolCallDetail>>(`/api/tool-calls/${id}`).then((body) => body.result);
  },

  /**
   * GET /api/threads/<turn_id>?channel= — one delegate turn's full block (the
   * subagent panel's read + WS refetch). turn_id is unique only per channel,
   * so the subagent's own `delegate:<name>:<agent_id>` channel is always sent,
   * and a block echoed back on any other channel rejects rather than reach a
   * caller as this turn. Its `context_size` seeds no ring entry — a delegate is
   * not one of the threads the ring reads.
   */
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

  /**
   * DELETE /api/threads/<turn_id>?type= (or ?channel= for a delegate turn) —
   * stop a running turn. `type` is forwarded as `thread()` forwards it and is
   * ignored for a delegate. Rejects on any failure, including a 200 whose ack
   * is neither a stop nor `no_active_turn`: an unrecognised answer must never
   * read as a stop that happened.
   */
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

  /**
   * GET /api/threads/batch?id[]= — many blocks in one round-trip, a pure
   * concatenation of the single-turn getter over the given ids (a read → GET).
   *
   * `type` is forwarded when supplied; the backend resolves it to a transcript channel.
   */
  batch(turnIds: number[], type?: string): Promise<{ blocks: ConversationTurnBlock[] }> {
    const q = new URLSearchParams();
    for (const id of turnIds) q.append('id[]', String(id));
    if (type) q.set('type', type);
    return api.get<SingleEnvelope<{ blocks: ConversationTurnBlock[] }>>(`/api/threads/batch?${q.toString()}`).then((body) => {
      const { blocks } = body.result;
      rememberContextSizes(blocks);
      return { blocks };
    });
  },
};
