import { defineStore } from 'pinia';
import { api } from '../composables/useApiClient';
import { HttpError } from '../services/ApiClient';
import type { WsPushEvent } from '../services/WebSocketService';

/** The turn an ask belongs to, as the backend stamps it on the ask. */
export interface AskOrigin {
  type: string;
  turn_id: number;
}

export interface PermissionAskData {
  action_id: string;
  summary: string;
  origin: AskOrigin | null;
}

export interface QuestionAnswer {
  label: string;
  description: string;
}

export interface QuestionAskData {
  question: string;
  answers: QuestionAnswer[];
  multi_select: boolean;
  origin: AskOrigin | null;
}

export type QuestionReply = { labels: string[] } | { other: string };

export type CodeReply = { code: string };

export interface HandoffAskData {
  tab_id: string;
  reason: string;
  origin: AskOrigin | null;
}

export interface CodeAskData {
  service: 'unifi';
  origin: AskOrigin | null;
}

interface AskBase {
  ask_id: string;
  asked_at: string;
}

export interface PermissionAsk extends AskBase {
  kind: 'permission';
  data: PermissionAskData;
}

export interface QuestionAsk extends AskBase {
  kind: 'question';
  data: QuestionAskData;
}

export interface HandoffAsk extends AskBase {
  kind: 'handoff';
  data: HandoffAskData;
}

export interface CodeAsk extends AskBase {
  kind: 'code';
  data: CodeAskData;
}

export type Ask = PermissionAsk | QuestionAsk | HandoffAsk | CodeAsk;

export type InlineAsk = PermissionAsk | QuestionAsk | CodeAsk;

export type RowAsk = PermissionAsk | HandoffAsk | CodeAsk;

interface ListingEnvelope<T> {
  success: true;
  result: T[];
  pagination: { page: number; limit: number; total: number };
}

const closedDuringRead = new Set<Set<string>>();
const replying = new Set<string>();

function noteClosed(askId: string): void {
  for (const closed of closedDuringRead) closed.add(askId);
}

let reportReplyFailure: (message: string) => void = () => {};

export function registerReplyFailureReporter(report: (message: string) => void): void {
  reportReplyFailure = report;
}

function failureMessage(err: unknown, fallback: string): string {
  return err instanceof HttpError && err.error ? err.error : fallback;
}

const idOf = (item: unknown): unknown => (item as { ask_id?: unknown } | null)?.ask_id;

export function readOrigin(raw: unknown): AskOrigin | null {
  if (raw == null || typeof raw !== 'object') return null;
  const o = raw as Partial<AskOrigin>;
  if (typeof o.type !== 'string' || typeof o.turn_id !== 'number') return null;
  return { type: o.type, turn_id: o.turn_id };
}

const text = (v: unknown): string => (typeof v === 'string' ? v : '');

function readAnswers(raw: unknown): QuestionAnswer[] | null {
  if (!Array.isArray(raw) || raw.length < 2 || raw.length > 4) return null;
  const answers: QuestionAnswer[] = [];
  for (const item of raw) {
    const a = (item ?? {}) as { label?: unknown; description?: unknown };
    if (typeof a.label !== 'string' || !a.label) return null;
    answers.push({ label: a.label, description: text(a.description) });
  }
  return answers;
}

function readAsk(raw: unknown): Ask | null {
  if (raw == null || typeof raw !== 'object') return null;
  const r = raw as { ask_id?: unknown; kind?: unknown; data?: unknown; asked_at?: unknown };
  if (typeof r.ask_id !== 'string' || !r.ask_id || r.data == null || typeof r.data !== 'object')
    return null;
  const d = r.data as Record<string, unknown>;
  const base = { ask_id: r.ask_id, asked_at: text(r.asked_at) };
  const origin = readOrigin(d.origin);
  if (r.kind === 'permission' && typeof d.action_id === 'string' && d.action_id) {
    return {
      ...base,
      kind: 'permission',
      data: { action_id: d.action_id, summary: text(d.summary), origin },
    };
  }
  const answers = r.kind === 'question' ? readAnswers(d.answers) : null;
  if (answers && typeof d.question === 'string' && d.question) {
    return {
      ...base,
      kind: 'question',
      data: { question: d.question, answers, multi_select: d.multi_select === true, origin },
    };
  }
  if (r.kind === 'handoff' && typeof d.tab_id === 'string' && d.tab_id) {
    return { ...base, kind: 'handoff', data: { tab_id: d.tab_id, reason: text(d.reason), origin } };
  }
  if (r.kind === 'code' && d.service === 'unifi') {
    return { ...base, kind: 'code', data: { service: 'unifi', origin } };
  }
  return null;
}

export const useAsksStore = defineStore('asks', {
  state: () => ({
    queue: [] as Ask[],
    shown: {} as Record<string, number>,
    drafts: {} as Record<string, QuestionReply>,
  }),

  getters: {
    inline(state): InlineAsk[] {
      return state.queue.filter((a): a is InlineAsk => a.kind !== 'handoff');
    },
    rows(state): RowAsk[] {
      return state.queue.filter((a): a is RowAsk => a.kind !== 'question');
    },
    questions(state): QuestionAsk[] {
      return state.queue.filter((a): a is QuestionAsk => a.kind === 'question');
    },
    offScreen(state): (PermissionAsk | CodeAsk)[] {
      return this.rows.filter(
        (a): a is PermissionAsk | CodeAsk => a.kind !== 'handoff' && (state.shown[a.ask_id] ?? 0) <= 0,
      );
    },
    handoffs(state): HandoffAsk[] {
      return state.queue.filter((a): a is HandoffAsk => a.kind === 'handoff');
    },
    handoffOn(): (tabId: string) => HandoffAsk | null {
      return (tabId) => this.handoffs.find((a) => a.data.tab_id === tabId) ?? null;
    },
  },

  actions: {
    route(frame: WsPushEvent): void {
      if (frame.type === 'ask_opened') this.enqueue(frame);
      else if (frame.type === 'ask_closed' && typeof frame.ask_id === 'string')
        this.remove(frame.ask_id);
    },

    enqueue(raw: unknown): void {
      const ask = readAsk(raw);
      if (ask == null) {
        console.error(
          '[asks] unreadable ask dropped:',
          (raw as { ask_id?: unknown } | null)?.ask_id,
        );
        return;
      }
      if (this.queue.some((a) => a.ask_id === ask.ask_id)) return;
      this.queue.push(ask);
    },

    markShown(askId: string): void {
      this.shown[askId] = (this.shown[askId] ?? 0) + 1;
    },

    unmarkShown(askId: string): void {
      const n = (this.shown[askId] ?? 0) - 1;
      if (n <= 0) delete this.shown[askId];
      else this.shown[askId] = n;
    },

    draft(askId: string, answer: QuestionReply): void {
      if ('labels' in answer ? answer.labels.length : answer.other) this.drafts[askId] = answer;
      else delete this.drafts[askId];
    },

    remove(askId: string): void {
      this.queue = this.queue.filter((a) => a.ask_id !== askId);
      delete this.drafts[askId];
      noteClosed(askId);
    },

    async gather<T>(read: () => Promise<T>, asksIn: (result: T) => unknown[]): Promise<T> {
      const closed = new Set<string>();
      closedDuringRead.add(closed);
      let result: T;
      try {
        result = await read();
      } finally {
        closedDuringRead.delete(closed);
      }
      for (const item of asksIn(result)) {
        const id = idOf(item);
        if (typeof id === 'string' && (closed.has(id) || replying.has(id))) continue;
        this.enqueue(item);
      }
      return result;
    },

    async refreshOpen(): Promise<void> {
      const queuedBefore = new Set(this.queue.map((a) => a.ask_id));
      let open: unknown[];
      try {
        open = await this.gather(
          async () => (await api.get<ListingEnvelope<unknown>>('/api/asks/open')).result,
          (listing) => listing,
        );
      } catch (err) {
        console.warn('[asks] open asks fetch failed:', err);
        return;
      }
      const listed = new Set(open.map(idOf));
      this.queue = this.queue.filter((a) => listed.has(a.ask_id) || !queuedBefore.has(a.ask_id));
    },

    async reply(askId: string, value: boolean | null | QuestionReply | CodeReply): Promise<void> {
      const kind = this.queue.find((a) => a.ask_id === askId)?.kind;
      await this.settle(
        askId,
        `/api/asks/reply/${encodeURIComponent(askId)}`,
        { value },
        kind === 'handoff' ? "Couldn't finish the hand-off" : "Couldn't send your answer",
      );
    },

    async dismiss(askId: string): Promise<void> {
      await this.settle(askId, `/api/asks/dismiss/${encodeURIComponent(askId)}`, undefined, "Couldn't skip the question");
    },

    async settle(askId: string, path: string, body: unknown, fallback: string): Promise<void> {
      const draft = this.drafts[askId];
      this.remove(askId);
      replying.add(askId);
      let failure: unknown = null;
      try {
        await api.post(path, body);
      } catch (err) {
        if (!(err instanceof HttpError && err.status === 404)) failure = err;
      } finally {
        replying.delete(askId);
      }
      if (failure == null) {
        noteClosed(askId);
        return;
      }
      console.warn(`[asks] ${path} failed:`, failure);
      if (draft) this.drafts[askId] = draft;
      reportReplyFailure(failureMessage(failure, fallback));
      void this.refreshOpen();
    },
  },
});
