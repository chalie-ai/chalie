import type { GetHost } from './types';
import { ApiClient, redirectToLogin } from './ApiClient';
import { clearTokens, getAccessToken, isAppMode } from './authTokens';

export interface WsMessageEvent {
  type: 'message';
  [k: string]: unknown;
}
export interface WsPingEvent {
  type: 'ping';
}

export type WsTurnStatus = 'updated' | 'deleted' | 'context_size';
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
  turn_id: number | null;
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
  | 'browser_tabs_changed'
  | 'project_created';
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
  private readonly http: ApiClient;
  private ws: WebSocket | null = null;
  private reconnectDelay = 1000;
  private readonly maxReconnectDelay = 30000;
  private reconnectTimer: Timer | null = null;
  private driftHandler: ((data: WsPushEvent) => void) | null = null;
  private disconnectHandler: (() => void) | null = null;
  private connectHandler: (() => void) | null = null;
  private connected = false;
  private intentionallyClosed = false;
  private tokenUsed: string | null = null;
  private rejectedToken: string | null = null;
  private connectGeneration = 0;

  private readonly staleThresholdMs = 90000;
  private readonly livenessCheckMs = 30000;
  private readonly connectTimeoutMs = 10000;
  private lastInboundAt = 0;
  private livenessTimer: Interval | null = null;
  private connectTimer: Timer | null = null;
  private connectStartedAt = 0;
  private hiddenAt = 0;
  private resumeListenersRegistered = false;
  private readonly onResume = (): void => {
    if (typeof document !== 'undefined' && document.visibilityState === 'hidden') {
      this.hiddenAt = Date.now();
      return;
    }
    this.reconnectDelay = 1000;
    const hiddenFor = this.hiddenAt ? Date.now() - this.hiddenAt : 0;
    this.hiddenAt = 0;
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
      this.connect();
    } else if (hiddenFor >= this.livenessCheckMs) {
      this.forceReconnect();
    } else {
      this.ensureAlive();
    }
  };

  constructor(private readonly getHost: GetHost) {
    this.http = new ApiClient(this.getHost);
  }

  private baseUrl(): string {
    const host = this.getHost();
    return host ? host.replace(/\/$/, '') : globalThis.location.origin;
  }
  private buildWsUrl(token: string): string {
    const base = this.baseUrl().replace(/^http/, 'ws') + '/ws';
    return `${base}?access_token=${encodeURIComponent(token)}`;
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

  private registerResumeListeners(): void {
    if (this.resumeListenersRegistered) return;
    this.resumeListenersRegistered = true;
    globalThis.addEventListener('focus', this.onResume);
    globalThis.addEventListener('pageshow', this.onResume);
    globalThis.addEventListener('online', this.onResume);
    if (typeof document !== 'undefined') {
      document.addEventListener('visibilitychange', this.onResume);
    }
  }
  private removeResumeListeners(): void {
    if (!this.resumeListenersRegistered) return;
    this.resumeListenersRegistered = false;
    globalThis.removeEventListener('focus', this.onResume);
    globalThis.removeEventListener('pageshow', this.onResume);
    globalThis.removeEventListener('online', this.onResume);
    if (typeof document !== 'undefined') {
      document.removeEventListener('visibilitychange', this.onResume);
    }
  }

  connect(): void {
    void this.openSocket();
  }

  private async openSocket(): Promise<void> {
    if (
      this.ws &&
      (this.ws.readyState === WebSocket.OPEN || this.ws.readyState === WebSocket.CONNECTING)
    ) {
      return;
    }
    this.intentionallyClosed = false;
    this.registerResumeListeners();
    const generation = ++this.connectGeneration;
    let token: string | null;
    try {
      token = await getAccessToken(this.rejectedToken ?? undefined);
    } catch {
      this.scheduleReconnect();
      return;
    }
    if (generation !== this.connectGeneration || this.intentionallyClosed) return;
    if (!token) {
      redirectToLogin();
      return;
    }
    if (
      this.ws &&
      (this.ws.readyState === WebSocket.OPEN || this.ws.readyState === WebSocket.CONNECTING)
    ) {
      return;
    }
    this.rejectedToken = null;
    this.tokenUsed = token;
    let ws: WebSocket;
    try {
      ws = new WebSocket(this.buildWsUrl(token));
    } catch (err) {
      console.warn('[WS] Failed to create WebSocket:', err);
      this.scheduleReconnect();
      return;
    }
    this.ws = ws;
    this.connectStartedAt = Date.now();

    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }

    this.clearConnectTimer();
    this.connectTimer = setTimeout(() => {
      this.connectTimer = null;
      if (this.ws !== ws || ws.readyState !== WebSocket.CONNECTING) return;
      this.dropSocket(ws);
      this.scheduleReconnect();
    }, this.connectTimeoutMs);

    ws.onopen = () => {
      this.clearConnectTimer();
      this.connected = true;
      this.reconnectDelay = 1000;
      this.lastInboundAt = Date.now();
      this.startLivenessWatch();
      try {
        this.connectHandler?.();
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
      const raw = data as { type?: string; message?: unknown };
      if (raw.type === 'error' && raw.message === 'vault_locked') {
        if (!isAppMode()) clearTokens();
        this.intentionallyClosed = true;
        this.rejectedToken = null;
        this.ws?.close();
        redirectToLogin();
        return;
      }
      if (raw.type === 'error' && raw.message === 'Unauthorized') {
        this.rejectedToken = this.tokenUsed;
      }
      this.dispatch(data);
    };
    ws.onclose = () => {
      this.clearConnectTimer();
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
    this.connectGeneration++;
    this.removeResumeListeners();
    this.stopLivenessWatch();
    this.clearConnectTimer();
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
  private clearConnectTimer(): void {
    if (this.connectTimer) {
      clearTimeout(this.connectTimer);
      this.connectTimer = null;
    }
  }
  private dropSocket(ws: WebSocket): void {
    if (this.ws === ws) this.ws = null;
    ws.onopen = null;
    ws.onmessage = null;
    ws.onclose = null;
    ws.onerror = null;
    try {
      ws.close();
    } catch {
    }
  }

  private forceReconnect(): void {
    this.stopLivenessWatch();
    this.clearConnectTimer();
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
      } catch {
      }
    }
    this.notifyDisconnect();
    this.connect();
  }

  private ensureAlive(): void {
    const ws = this.ws;
    if (
      ws &&
      ws.readyState === WebSocket.CONNECTING &&
      Date.now() - this.connectStartedAt > this.connectTimeoutMs
    ) {
      this.clearConnectTimer();
      this.dropSocket(ws);
      this.connect();
      return;
    }
    if (!this.isConnected) {
      this.connect();
      return;
    }
    if (Date.now() - this.lastInboundAt > this.staleThresholdMs) this.forceReconnect();
  }

  send(
    text: string,
    onSendFailure: () => void,
    files: File[],
    threadId: number,
    type: string,
    projectId: number | null,
    thinkingLevel?: string,
  ): Promise<TurnSendResult | null> {
    if (!this.isConnected) {
      onSendFailure();
      return Promise.resolve(null);
    }
    return this.postChat(text, files, threadId, onSendFailure, type, projectId, thinkingLevel);
  }

  private postChat(
    text: string,
    files: File[],
    threadId: number,
    onSendFailure: () => void,
    type: string,
    projectId: number | null,
    thinkingLevel?: string,
  ): Promise<TurnSendResult | null> {
    const form = new FormData();
    form.append('text', text);
    form.append('type', type);
    if (projectId != null) form.append('project_id', String(projectId));
    if (thinkingLevel != null) form.append('thinking_level', thinkingLevel);
    for (const file of files) form.append('files', file, file.name);
    const path = `/api/threads/${threadId}`;
    return this.http
      .upload<{ result: TurnSendResult }>(path, form)
      .then((body) => body.result)
      .catch(() => {
        onSendFailure();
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
