import type { GetHost } from './types';
import { ConfigType } from '../config/configType';

export interface WsMessageEvent {
  type: 'message';
  [k: string]: unknown;
}
export interface WsPingEvent {
  type: 'ping';
}

export type WsTurnStatus = 'updated' | 'provider_retry' | 'context_size';
export interface WsTurnSignal {
  status: WsTurnStatus;
  type?: string | null;
  channel?: string;
  thread_id?: number | null;
  context_size?: number;
  [k: string]: unknown;
}

export type WsToolCallState = 'started' | 'done' | 'error';
export interface WsToolCallEvent {
  id: number;
  tool_name: string;
  params: Record<string, unknown> | null;
  summary: string;
  created_at: string;
  ended_at: string | null;
  state: WsToolCallState;
  type?: string | null;
  channel?: string;
  thread_id: number | null;
  transcript_row_id?: number | null;
  delegate?: DelegateRef | null;
}

export interface DelegateRef {
  channel: string;
  thread_id: number;
  working?: boolean;
  crashed?: boolean;
  cancelled?: boolean;
}

export type TurnExecutionState = 'working' | 'completed' | 'cancelled' | 'crashed';
export interface WsTurnExecutionEvent {
  id: number;
  channel: string;
  type?: string | null;
  thread_id: number;
  started_at: string;
  ended_at: string | null;
  cancel_requested: boolean;
  state: TurnExecutionState;
  stop_reason: string | null;
}

export type WsPushType =
  | 'task'
  | 'ask_opened'
  | 'ask_closed'
  | 'intent'
  | 'capability_alert'
  | 'browser_tabs_changed';
export interface WsPushEvent {
  type: WsPushType;
  [k: string]: unknown;
}

export interface TurnSendResult {
  queued: boolean;
  thread_id: number;
  execution: (WsTurnExecutionEvent & { input_id: number | null }) | null;
}

export type WsInboundEvent =
  | WsMessageEvent
  | WsPingEvent
  | WsTurnSignal
  | WsTurnExecutionEvent
  | WsToolCallEvent
  | WsPushEvent;

type Timer = ReturnType<typeof setTimeout>;
type Interval = ReturnType<typeof setInterval>;

export class WebSocketService {
  private ws: WebSocket | null = null;
  private reconnectDelay = 1000;
  private readonly maxReconnectDelay = 30000;
  private reconnectTimer: Timer | null = null;
  private driftHandler: ((data: WsPushEvent) => void) | null = null;
  private disconnectHandler: (() => void) | null = null;
  private connectHandler: (() => void) | null = null;
  private connected = false;
  private intentionallyClosed = false;

  private readonly staleThresholdMs = 90000;
  private readonly livenessCheckMs = 30000;
  private lastInboundAt = 0;
  private livenessTimer: Interval | null = null;
  private readonly onFocus = (): void => this.ensureAlive();

  constructor(private readonly getHost: GetHost) {}

  private baseUrl(): string {
    const host = this.getHost();
    return host ? host.replace(/\/$/, '') : globalThis.location.origin;
  }
  private buildWsUrl(): string {
    return this.baseUrl().replace(/^http/, 'ws') + '/ws';
  }
  private buildHttpUrl(path: string): string {
    return this.baseUrl() + path;
  }

  onDrift(handler: (data: WsPushEvent) => void): void {
    this.driftHandler = handler;
  }
  onDisconnect(handler: () => void): void {
    this.disconnectHandler = handler;
  }
  onConnect(handler: () => void): void {
    this.connectHandler = handler;
  }

  connect(): void {
    if (
      this.ws &&
      (this.ws.readyState === WebSocket.OPEN || this.ws.readyState === WebSocket.CONNECTING)
    ) {
      return;
    }
    this.intentionallyClosed = false;
    globalThis.addEventListener('focus', this.onFocus);
    let ws: WebSocket;
    try {
      ws = new WebSocket(this.buildWsUrl());
    } catch (err) {
      console.warn('[WS] Failed to create WebSocket:', err);
      this.scheduleReconnect();
      return;
    }
    this.ws = ws;

    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }

    ws.onopen = () => {
      this.connected = true;
      this.reconnectDelay = 1000;
      this.lastInboundAt = Date.now();
      this.startLivenessWatch();
      try {
        this.connectHandler?.();
        // eslint-disable-next-line no-empty
      } catch {
      }
    };
    ws.onmessage = (event: MessageEvent) => {
      this.lastInboundAt = Date.now();
      let data: WsInboundEvent;
      try {
        data = JSON.parse(event.data as string) as WsInboundEvent;
      } catch {
        return;
      }
      this.dispatch(data);
    };
    ws.onclose = () => {
      this.connected = false;
      this.stopLivenessWatch();
      this.notifyDisconnect();
      if (!this.intentionallyClosed) this.scheduleReconnect();
    };
    ws.onerror = () => {
    };
  }

  close(): void {
    this.intentionallyClosed = true;
    globalThis.removeEventListener('focus', this.onFocus);
    this.stopLivenessWatch();
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    if (this.ws) {
      this.ws.close();
      this.ws = null;
    }
    this.connected = false;
  }

  get isConnected(): boolean {
    return this.connected && this.ws?.readyState === WebSocket.OPEN;
  }

  private notifyDisconnect(): void {
    this.disconnectHandler?.();
  }

  private scheduleReconnect(): void {
    if (this.intentionallyClosed || this.reconnectTimer) return;
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null;
      this.connect();
    }, this.reconnectDelay);
    this.reconnectDelay = Math.min(this.reconnectDelay * 1.5, this.maxReconnectDelay);
  }

  private startLivenessWatch(): void {
    this.stopLivenessWatch();
    this.livenessTimer = setInterval(() => this.checkLiveness(), this.livenessCheckMs);
  }
  private stopLivenessWatch(): void {
    if (this.livenessTimer) {
      clearInterval(this.livenessTimer);
      this.livenessTimer = null;
    }
  }
  private checkLiveness(): void {
    if (this.intentionallyClosed) return;
    if (Date.now() - this.lastInboundAt > this.staleThresholdMs) this.forceReconnect();
  }
  private forceReconnect(): void {
    this.stopLivenessWatch();
    const stale = this.ws;
    this.ws = null;
    this.connected = false;
    if (stale) {
      stale.onopen = null;
      stale.onmessage = null;
      stale.onclose = null;
      stale.onerror = null;
      try {
        stale.close();
        // eslint-disable-next-line no-empty
      } catch {
      }
    }
    this.notifyDisconnect();
    this.connect();
  }

  private ensureAlive(): void {
    if (!this.isConnected) {
      this.connect();
      return;
    }
    if (Date.now() - this.lastInboundAt > this.staleThresholdMs) this.forceReconnect();
  }

  send(
    text: string,
    onSendFailure: (message: string) => void = () => {
    },
    files: File[] = [],
    threadId: number | null = null,
    type: string = ConfigType.USER,
  ): Promise<TurnSendResult | null> {
    if (!this.isConnected) {
      onSendFailure('Not connected. Please wait...');
      return Promise.resolve(null);
    }
    return this.postChat(text, files, threadId, onSendFailure, type);
  }

  private postChat(
    text: string,
    files: File[],
    threadId: number | null,
    onSendFailure: (message: string) => void,
    type: string = ConfigType.USER,
  ): Promise<TurnSendResult | null> {
    const form = new FormData();
    form.append('text', text);
    form.append('type', type);
    for (const file of files) form.append('files', file, file.name);
    const path = `/api/threads/${threadId ?? -1}`;
    return fetch(this.buildHttpUrl(path), {
      method: 'POST',
      credentials: 'same-origin',
      body: form,
    })
      .then(async (resp) => {
        if (!resp.ok) {
          onSendFailure('Chat request failed.');
          return null;
        }
        const body = (await resp.json()) as { result: TurnSendResult };
        return body.result;
      })
      .catch(() => {
        onSendFailure('Chat request failed.');
        return null;
      });
  }

  private dispatch(data: WsInboundEvent): void {
    if (data.type === 'ping') {
      if (this.ws?.readyState === WebSocket.OPEN) this.ws.send(JSON.stringify({ type: 'pong' }));
      return;
    }
    this.driftHandler?.(data as WsPushEvent);
  }
}
