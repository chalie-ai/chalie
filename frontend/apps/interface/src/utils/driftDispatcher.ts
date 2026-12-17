import type { DelegateRef, TurnExecutionState, WsPushEvent, WsTurnExecutionEvent } from '@chalie/shared';
import { useAsksStore } from '@chalie/shared';
import { conversation as convoApi } from '../api/conversation';
import { clearLiveTurn, finishLiveTool, setDelegateState, setLiveText, setLiveToolDelegate, settleLiveText, startLiveTool } from './liveActTrail';
import { reconcileCancelledTurn, supersedeReconcile } from './cancelReconcile';
import { isDelegateChannel } from './delegateChannel';
import {
  findTurnType,
  hasDelegateSurface,
  nextTicket,
  removeTurn,
  setTurnDone,
  setTurnWorking,
  upsertDelegateTurn,
  upsertTurnToSurfaces,
} from './turnDom';
import { useBrowserStore } from '../stores/browser';
import { useContextSizeStore } from '../stores/contextSize';
import { useCompactionStore } from '../stores/compaction';
import { useVoiceTranscriptsStore } from '../stores/voiceTranscripts';
import { usePendingStore } from '../stores/pending';
import { useAgentsStore } from '../stores/agents';
import { useTurnsStore } from '../stores/turns';
import type { Agent } from '../api/agents';

export interface SessionHooks {
  getPanelThreadId(): number | null;
  getPanelType(): string;
  finishTurn(turnId: number, type: string): Promise<void>;
  closePanel?(): void;
  refreshArchivedCount?(): void;
}

let _hooks: SessionHooks | null = null;

export function registerSessionHooks(hooks: SessionHooks): void {
  _hooks = hooks;
}

function hooks(): SessionHooks {
  if (!_hooks) {
    throw new Error('driftDispatcher: session hooks not registered — session.init() must run first');
  }
  return _hooks;
}

function resolveFrameType(turnId: number, rawType: string | null | undefined): string | null {
  if (rawType != null) return rawType;
  const domType = findTurnType(turnId);
  if (domType != null) return domType;
  const h = hooks();
  if (h.getPanelThreadId() === turnId) return h.getPanelType();
  return null;
}

function delegateChannel(data: WsPushEvent): string | null {
  const channel = (data as { channel?: unknown }).channel;
  return isDelegateChannel(channel) ? channel : null;
}

export function isOpenPanelTurn(turnId: number, type: string): boolean {
  if (!_hooks) return false;
  return _hooks.getPanelThreadId() === turnId && _hooks.getPanelType() === type;
}

const TURN_EXECUTION_STATES: ReadonlySet<string> = new Set([
  'working', 'completed', 'cancelled', 'crashed',
]);

export function isToolCallEvent(data: WsPushEvent): boolean {
  return (data as { tool_name?: string }).tool_name != null;
}

export function isTurnSignal(data: WsPushEvent): boolean {
  return (data as { status?: string }).status != null;
}

export function isTurnExecutionEvent(data: WsPushEvent): boolean {
  const exec = data as unknown as WsTurnExecutionEvent;
  return (
    typeof exec.state === 'string' && TURN_EXECUTION_STATES.has(exec.state)
    && exec.thread_id != null && exec.started_at != null
  );
}

export function dispatchDrift(data: WsPushEvent): void {
  if (_dispatchToolCall(data)) return;
  if (_dispatchTurnSignal(data)) return;
  if (_dispatchTurnExecution(data)) return;
  _dispatchSimpleEvent(data);
}

function _dispatchToolCall(data: WsPushEvent): boolean {
  if (!isToolCallEvent(data)) return false;
  const turnId = (data as { thread_id?: number | null }).thread_id ?? null;
  if (turnId == null) return true;
  const feed = delegateChannel(data) ?? resolveFrameType(turnId, (data as { type?: string | null }).type);
  if (feed == null) {
    console.warn('[driftDispatcher] tool_call frame for turn', turnId, 'has no resolvable type — dropped');
    return true;
  }
  const frame = data as {
    id?: number;
    tool_name?: string;
    params?: Record<string, unknown> | null;
    summary?: string;
    state?: string;
    delegate?: DelegateRef | null;
  };
  if (frame.state === 'started') {
    startLiveTool(feed, turnId, frame.id ?? null, frame.tool_name ?? '', frame.summary, frame.params ?? null);
  } else {
    finishLiveTool(feed, turnId, frame.id ?? null, frame.state === 'done');
  }
  if (frame.delegate != null) setLiveToolDelegate(feed, turnId, frame.id ?? null, frame.delegate);
  return true;
}

function reloadShownTurn(turnId: number | null | undefined, feed: string): boolean {
  const turns = useTurnsStore();
  if (turnId == null || !turns.isShown(turnId)) return false;
  void turns.load(turnId, feed);
  return true;
}

function _dispatchTurnSignal(data: WsPushEvent): boolean {
  if (!isTurnSignal(data)) return false;
  const status = (data as { status?: string }).status;
  const turnId = (data as { thread_id?: number | null }).thread_id ?? null;
  const channel = delegateChannel(data);
  switch (status) {
    case 'updated': {
      if (turnId == null) return true;
      const signal = data as { turn_id?: number | null; stream_id?: number | null };
      const changed = signal.turn_id;
      const streamId = typeof signal.stream_id === 'number' ? signal.stream_id : null;
      if (channel != null) {
        if (streamId != null) settleLiveText(channel, turnId, streamId);
        if (reloadShownTurn(changed, channel)) return true;
        if (hasDelegateSurface(channel, turnId)) void refetchDelegate(turnId, channel);
        return true;
      }
      const type = resolveFrameType(turnId, (data as { type?: string | null }).type);
      if (type == null) {
        console.warn('[driftDispatcher] turn_signal "updated" for turn', turnId, 'has no resolvable type — dropped');
        return true;
      }
      if (streamId != null) settleLiveText(type, turnId, streamId);
      const shown = reloadShownTurn(changed, type);
      if (supersedeReconcile(turnId, type) || !shown) void refetchThread(turnId, type);
      return true;
    }
    case 'streaming': {
      if (turnId == null) return true;
      const stream = data as { stream_id?: unknown; text?: unknown; thinking?: unknown };
      if (typeof stream.stream_id !== 'number' || typeof stream.text !== 'string') return true;
      const thinking = typeof stream.thinking === 'string' ? stream.thinking : '';
      const feed = channel ?? resolveFrameType(turnId, (data as { type?: string | null }).type);
      if (feed == null) {
        console.warn('[driftDispatcher] turn_signal "streaming" for turn', turnId, 'has no resolvable type — dropped');
        return true;
      }
      setLiveText(feed, turnId, stream.stream_id, stream.text, thinking);
      return true;
    }
    case 'deleted': {
      if (turnId == null) return true;
      const type = resolveFrameType(turnId, (data as { type?: string | null }).type);
      if (type == null) return true;
      removeTurn(turnId, type);
      if (isOpenPanelTurn(turnId, type)) hooks().closePanel?.();
      hooks().refreshArchivedCount?.();
      return true;
    }
    case 'context_size': {
      if (turnId == null) return true;
      if (channel != null) return true;
      const type = resolveFrameType(turnId, (data as { type?: string | null }).type);
      if (type == null) {
        console.warn('[driftDispatcher] turn_signal "context_size" for turn', turnId, 'has no resolvable type — dropped');
        return true;
      }
      const signal = data as { context_size?: number | null };
      if (signal.context_size == null) return true;
      useContextSizeStore().set(type, turnId, signal.context_size);
      return true;
    }
    case 'compacting':
    case 'compacted': {
      if (turnId == null || channel != null) return true;
      const type = resolveFrameType(turnId, (data as { type?: string | null }).type);
      if (type == null) return true;
      const compaction = useCompactionStore();
      if (status === 'compacting') {
        compaction.start(type, turnId);
        return true;
      }
      const signal = data as { tokens_saved?: number | null; after_id?: number | null };
      compaction.finish(
        type,
        turnId,
        signal.tokens_saved == null ? null : { tokensSaved: signal.tokens_saved, afterId: signal.after_id ?? null },
      );
      return true;
    }
    case 'voice_transcript': {
      const signal = data as { transcript_id?: number; state?: string };
      if (signal.transcript_id == null) return true;
      if (signal.state !== 'pending' && signal.state !== 'ready' && signal.state !== 'failed') {
        console.warn('[driftDispatcher] voice_transcript frame has unknown state', signal.state, '— dropped');
        return true;
      }
      useVoiceTranscriptsStore().record(signal.transcript_id, signal.state);
      return true;
    }
    case 'message_queue': {
      if (channel != null) return true;
      const type = (data as { type?: string | null }).type;
      if (type == null || type === '') return true;
      void usePendingStore().refresh(type);
      return true;
    }
    default:
      return false;
  }
}

function _dispatchTurnExecution(data: WsPushEvent): boolean {
  if (!isTurnExecutionEvent(data)) return false;
  const exec = data as unknown as WsTurnExecutionEvent;
  const channel = delegateChannel(data);
  if (channel != null) {
    _dispatchDelegateExecution(exec.thread_id, channel, exec.state, exec.turn_id);
    return true;
  }
  const type = resolveFrameType(exec.thread_id, exec.type);
  if (type == null) {
    console.warn('[driftDispatcher] turn_execution frame for turn', exec.thread_id, 'has no resolvable type — dropped');
    return true;
  }
  const h = hooks();

  if (exec.state === 'working') {
    setTurnWorking(exec.thread_id, type, true);
    void refetchThread(exec.thread_id, type);
    return true;
  }

  if (exec.state === 'cancelled') {
    _dispatchCancelled(exec.thread_id, type);
    return true;
  }

  setTurnWorking(exec.thread_id, type, false);
  clearLiveTurn(type, exec.thread_id);
  reloadShownTurn(exec.turn_id, type);
  void refetchThread(exec.thread_id, type, { force: true }).catch((err: unknown) => {
    console.warn('[driftDispatcher] settle refetch failed for turn', exec.thread_id, type, err);
  });
  if (!isOpenPanelTurn(exec.thread_id, type)) {
    setTurnDone(exec.thread_id, type, true);
  } else {
    void convoApi.markThreadRead(exec.thread_id, type).catch((err: unknown) => {
      console.warn('[driftDispatcher] mark-read failed for turn', exec.thread_id, type, err);
    });
  }
  void h.finishTurn(exec.thread_id, type);
  return true;
}

function _dispatchDelegateExecution(
  turnId: number,
  channel: string,
  state: TurnExecutionState,
  changed: number | null,
): void {
  const terminal = state !== 'working';
  setDelegateState(channel, turnId, state);
  if (terminal) {
    clearLiveTurn(channel, turnId);
    reloadShownTurn(changed, channel);
  }
  if (!hasDelegateSurface(channel, turnId)) return;
  void refetchDelegate(turnId, channel, { force: terminal });
}

export async function refetchDelegate(
  turnId: number,
  channel: string,
  options: { force?: boolean } = {},
): Promise<void> {
  const ticket = nextTicket();
  try {
    const block = await convoApi.delegateThread(turnId, channel);
    if (block.turns.length) upsertDelegateTurn(block, { ...options, ticket });
  } catch (err) {
    console.warn('[driftDispatcher] delegate refetch failed for turn', turnId, channel, err);
  }
}

export async function refetchThread(
  turnId: number,
  type: string,
  options: { force?: boolean } = {},
): Promise<void> {
  const ticket = nextTicket();
  const block = await convoApi.thread(turnId, type);
  if (block.type !== type) {
    console.warn(
      '[driftDispatcher] refetched turn', turnId, 'came back as type', block.type,
      'but was requested as', type, '— trusting the fetched type',
    );
  }
  upsertTurnToSurfaces(block, block.type, { ...options, ticket });
}

function _dispatchCancelled(turnId: number, type: string): void {
  void reconcileCancelledTurn(turnId, type).then((removed) => {
    if (removed && isOpenPanelTurn(turnId, type)) hooks().closePanel?.();
  });
}

function _dispatchSimpleEvent(data: WsPushEvent): boolean {
  switch (data.type as string) {
    case 'capability_alert':
      return true;
    case 'ask_opened':
    case 'ask_closed':
      useAsksStore().route(data);
      if (data.type === 'ask_opened' && (data as { kind?: unknown }).kind === 'handoff') {
        void useBrowserStore().refresh();
      }
      return true;
    case 'browser_tabs_changed':
      void useBrowserStore().refresh();
      return true;
    case 'agent_changed':
      useAgentsStore().apply((data as unknown as { agent: Agent }).agent);
      return true;
    default:
      return false;
  }
}
