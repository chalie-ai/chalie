import { reactive } from 'vue';
import type { DelegateRef, TurnExecutionState } from '@chalie/shared';
import { isDelegateChannel } from './delegateChannel';

export interface LiveToolPill {
  id: string;
  name: string;
  params: Record<string, unknown> | null;
  summary: string | undefined;
  ok?: boolean;
  resolved: boolean;
  delegate: DelegateRef | null;
}

export interface LiveTrail {
  rowId: number;
  pills: LiveToolPill[];
}

export interface LiveText {
  streamId: number;
  text: string;
  thinking: string;
  settled: boolean;
}

interface LiveToolState {
  liveTools: Record<number, LiveToolPill[]>;
  liveText: Record<number, LiveText>;
}

const _feeds = new Map<string, LiveToolState>();

function feedState(type: string): LiveToolState {
  let s = _feeds.get(type);
  if (!s) {
    s = reactive<LiveToolState>({ liveTools: {}, liveText: {} });
    _feeds.set(type, s);
  }
  return s;
}

export function startLiveTool(
  type: string,
  turnId: number,
  callId: number | null,
  name: string,
  summary?: string,
  params: Record<string, unknown> | null = null,
): void {
  if (callId == null) return;
  const s = feedState(type);
  const id = String(callId);
  if (s.liveTools[turnId]?.some((p) => p.id === id)) return;
  const pill: LiveToolPill = {
    id,
    name,
    params,
    summary,
    ok: false,
    resolved: false,
    delegate: null,
  };
  s.liveTools[turnId] = [...(s.liveTools[turnId] ?? []), pill];
}

export function setLiveToolDelegate(type: string, turnId: number, callId: number | null, delegate: DelegateRef): void {
  if (callId == null) return;
  const s = feedState(type);
  const key = String(callId);
  const pills = s.liveTools[turnId];
  const pill = pills?.find((p) => p.id === key);
  if (!pills || !pill) return;
  if (pill.delegate?.channel === delegate.channel && pill.delegate.thread_id === delegate.thread_id) return;
  s.liveTools[turnId] = pills.map((p) =>
    p.id === key ? { ...p, delegate: { channel: delegate.channel, thread_id: delegate.thread_id } } : p,
  );
}

export function finishLiveTool(type: string, turnId: number, callId: number | null, ok: boolean): void {
  if (callId == null) return;
  const s = feedState(type);
  const key = String(callId);
  const pills = s.liveTools[turnId];
  if (!pills?.some((p) => p.id === key && !p.resolved)) return;
  s.liveTools[turnId] = pills.map((p) =>
    p.id === key ? { ...p, resolved: true, ok } : p,
  );
}

export function liveTrailsFor(type: string, turnId: number): LiveTrail[] {
  const s = feedState(type);
  const pills = s.liveTools[turnId];
  return pills ? [{ rowId: turnId, pills }] : [];
}

export function setLiveText(type: string, threadId: number, streamId: number, text: string, thinking: string): void {
  const s = feedState(type);
  const cur = s.liveText[threadId];
  if (cur != null && streamId < cur.streamId) return;
  if (cur != null && streamId === cur.streamId) {
    s.liveText[threadId] = { ...cur, text, thinking };
    return;
  }
  s.liveText[threadId] = { streamId, text, thinking, settled: false };
}

export function settleLiveText(type: string, threadId: number, streamId: number): void {
  const s = feedState(type);
  const cur = s.liveText[threadId];
  if (cur != null && !cur.settled && cur.streamId <= streamId) s.liveText[threadId] = { ...cur, settled: true };
}

export function dropSettledLiveText(type: string, threadId: number): void {
  const s = feedState(type);
  if (s.liveText[threadId]?.settled) delete s.liveText[threadId];
}

export function liveTextFor(type: string, threadId: number): LiveText | null {
  const s = feedState(type);
  const e = s.liveText[threadId];
  return e != null && !e.settled && (e.text !== '' || e.thinking !== '') ? e : null;
}

export function clearLiveTurn(type: string, turnId: number): void {
  const s = feedState(type);
  delete s.liveTools[turnId];
  delete s.liveText[turnId];
}

export function clearLiveTurnsForToolCallsResolved(type: string, turnId: number, hasToolCalls: boolean): void {
  if (!hasToolCalls) return;
  const s = feedState(type);
  const live = s.liveTools[turnId]?.filter((p) => !p.resolved);
  if (live?.length) s.liveTools[turnId] = live;
  else delete s.liveTools[turnId];
}

export function clearAll(type: string): void {
  const s = feedState(type);
  s.liveTools = {};
  s.liveText = {};
}

const _delegateStates = reactive(new Map<string, TurnExecutionState>());

export function setDelegateState(channel: string, turnId: number, state: TurnExecutionState): void {
  _delegateStates.set(`${channel}#${turnId}`, state);
}

export function delegateState(delegate: DelegateRef): TurnExecutionState {
  const seen = _delegateStates.get(`${delegate.channel}#${delegate.thread_id}`);
  if (seen) return seen;
  if (delegate.working ?? true) return 'working';
  if (delegate.crashed) return 'crashed';
  return delegate.cancelled ? 'cancelled' : 'completed';
}

export function clearDelegateFeeds(): void {
  for (const feed of _feeds.keys()) {
    if (isDelegateChannel(feed)) clearAll(feed);
  }
  for (const [key, state] of _delegateStates) {
    if (state === 'working') _delegateStates.delete(key);
  }
}
