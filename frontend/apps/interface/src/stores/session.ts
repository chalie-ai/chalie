import { defineStore } from 'pinia';
import type { DelegateRef, WsPushEvent } from '@chalie/shared';
import { AuthError, ConfigType, getWebSocket, useAsksStore } from '@chalie/shared';
import { extractText } from '../composables/useMarkup';
import { conversation as convoApi } from '../api/conversation';
import {
  dispatchDrift,
  refetchDelegate,
  refetchThread,
  registerSessionHooks,
} from '../utils/driftDispatcher';
import { reconcileCancelledTurn } from '../utils/cancelReconcile';
import { clearDelegateFeeds, clearLiveTurn } from '../utils/liveActTrail';
import { turnSpeechText } from '../utils/speech';
import { clearSendEcho, mountSendEcho } from '../utils/sendEcho';
import { parseQuoteBlocks } from '../utils/quoteBlocks';
import {
  getTurnEl,
  isTurnWorking,
  lastUserText,
  liveWorkingKeys,
  removeTurn,
  nextTicket,
  resolveScopeContainer,
  setTurnDone,
  setTurnWorking,
  threadKey,
  upsertTurnToSurfaces,
} from '../utils/turnDom';
import type { ThinkingLevel } from '../api/system';
import { usePendingStore } from './pending';
import { useDraftsStore } from './drafts';
import { useNotificationsStore } from './notifications';
import { registerPanelView, useBrowserStore } from './browser';
import { useVoiceTranscriptsStore } from './voiceTranscripts';
import { useCompactionStore } from './compaction';
import { useAgentsStore } from './agents';

let _initialized = false;
let _connectedOnce = false;

const _stopping = new Set<string>();

type StopOutcome = 'cancelled' | 'ended';

const FILE_PLACEHOLDER = '[File attached]';

export const NEW_THREAD_ID = -1;

export const useSessionStore = defineStore('session', {
  state: () => ({
    _offlineWorking: new Set<string>(),
    _offlineSubtaskTurns: new Set<string>(),
    historyLoading: false,
    threadExpanding: false,
    panelThreadId: null as number | null,
    newThreadProject: null as number | null,
    panelType: ConfigType.USER as string,
    panelTitle: '',
    panelDelegate: null as DelegateRef | null,
    panelDelegateTitle: '',
    listArchived: false,
    archivedCount: 0,
    renameTick: 0,
    reconnectTick: 0,
    searchOpen: false,
    schedulerDockOpen: false,
    _onAuthFailure: null as (() => void) | null,
    _loadRecentCallback: null as (() => Promise<void>) | null,
  }),

  getters: {
    threadOpen: (state): boolean => state.panelThreadId != null,
  },

  actions: {
    init(): void {
      if (_initialized) return;
      _initialized = true;

      const ws = getWebSocket();

      registerSessionHooks({
        getPanelThreadId: () => this.panelThreadId,
        getPanelType: () => this.panelType,
        finishTurn: (turnId, type) => this._finishTurn(turnId, type),
        closePanel: () => this.closeThreadPanel(),
        refreshArchivedCount: () => void this.refreshArchivedCount(),
      });
      registerPanelView(() => ({ turnId: this.panelThreadId, type: this.panelType }));

      ws.onConnect(() => {
        void this._reconcileWorking();
        void this._refreshRunningSubagents();
        void useAgentsStore().refresh();
        for (const type of Object.values(ConfigType)) void usePendingStore().refresh(type);
        void useAsksStore()
          .refreshOpen()
          .then(() => useBrowserStore().refresh());
        const delegate = this.panelDelegate;
        if (delegate) void refetchDelegate(delegate.thread_id, delegate.channel);
        if (_connectedOnce) {
          this.reconnectTick += 1;
          if (this.panelThreadId != null && this.panelThreadId !== NEW_THREAD_ID) {
            void refetchThread(this.panelThreadId, this.panelType).catch((err: unknown) =>
              console.warn('[Session] Open thread re-read after reconnect failed:', err),
            );
          }
        }
        _connectedOnce = true;
      });

      ws.onDisconnect(() => {
        for (const key of liveWorkingKeys()) this._offlineWorking.add(key);
        for (const el of Array.from(document.querySelectorAll<HTMLElement>('[data-working][data-thread-id]'))) {
          const turnId = Number(el.getAttribute('data-thread-id'));
          const type = el.getAttribute('data-type') ?? ConfigType.USER;
          if (!Number.isNaN(turnId)) this._offlineWorking.add(threadKey(turnId, type));
        }
        for (const key of this._offlineWorking) {
          const idx = key.indexOf(':');
          const type = key.slice(0, idx);
          const turnId = Number(key.slice(idx + 1));
          setTurnWorking(turnId, type, false);
        }
        for (const el of Array.from(document.querySelectorAll<HTMLElement>('[data-subtasks-running][data-thread-id][data-type]'))) {
          this._offlineSubtaskTurns.add(threadKey(Number(el.dataset.threadId), el.dataset.type ?? ConfigType.USER));
        }
        clearDelegateFeeds();
        useVoiceTranscriptsStore().forgetPending();
        useCompactionStore().forgetRunning();
      });

      ws.onDrift((data: WsPushEvent) => {
        dispatchDrift(data);
      });

      ws.connect();
    },

    onAuthFailure(cb: () => void): void {
      this._onAuthFailure = cb;
    },

    async _reconcileWorking(): Promise<void> {
      for (const key of Array.from(this._offlineWorking)) {
        const idx = key.indexOf(':');
        const type = key.slice(0, idx);
        const turnId = Number(key.slice(idx + 1));

        let block;
        const ticket = nextTicket();
        try {
          block = await convoApi.thread(turnId, type);
        } catch (err) {
          console.warn('[Session] Working re-read after reconnect failed, retried on the next one:', key, err);
          continue;
        }
        this._offlineWorking.delete(key);
        if (block.working) {
          setTurnWorking(turnId, type, true);
        } else {
          upsertTurnToSurfaces(block, type, { ticket });
          if (turnId !== this.panelThreadId || type !== this.panelType) setTurnDone(turnId, type, true);
          void this._finishTurn(turnId, type);
        }
      }
    },

    async _refreshRunningSubagents(): Promise<void> {
      for (const key of Array.from(this._offlineSubtaskTurns)) {
        const idx = key.indexOf(':');
        const type = key.slice(0, idx);
        const turnId = Number(key.slice(idx + 1));
        const ticket = nextTicket();
        let block;
        try {
          block = await convoApi.thread(turnId, type);
        } catch (err) {
          console.warn('[Session] Running-subagent re-read failed for', key, '— retried on the next reconnect:', err);
          continue;
        }
        this._offlineSubtaskTurns.delete(key);
        upsertTurnToSurfaces(block, type, { ticket });
      }
    },

    newThreadPanel(type: string): { projectId: number | null } | null {
      if (this.panelThreadId === NEW_THREAD_ID && this.panelType === type) {
        return { projectId: this.newThreadProject };
      }
      return null;
    },

    async sendMessage(
      text: string,
      files: File[],
      threadId: number,
      type: string,
      panel: { projectId: number | null } | null,
      thinkingLevel?: ThinkingLevel,
    ): Promise<boolean> {
      const body = text || FILE_PLACEHOLDER;
      mountSendEcho(body, threadId, type, files);
      const onFailure = (): void => this._onSendFailure(threadId, type);
      const result = await getWebSocket().send(
        body, onFailure, files, threadId, type, panel?.projectId ?? null, thinkingLevel,
      );
      if (threadId !== NEW_THREAD_ID) {
        if (result?.queued) {
          await usePendingStore().refresh(type);
          clearSendEcho(threadId, type);
        }
        return result != null;
      }
      clearSendEcho(threadId, type);
      if (!result) return false;
      this.listArchived = false;
      if (result.queued) return true;
      if (panel && this.newThreadPanel(type)?.projectId === panel.projectId) {
        useDraftsStore().move(threadKey(NEW_THREAD_ID, type), threadKey(result.thread_id, type));
        this.openThreadPanel(result.thread_id, type);
      }
      return true;
    },

    _onSendFailure(threadId: number, type: string): void {
      console.warn('[Session] Send failed:', threadId, type);
      clearSendEcho(threadId, type);
    },

    async _finishTurn(turnId: number, type: string = ConfigType.USER): Promise<void> {
      if (!document.hasFocus()) {
        try {
          const last = (await convoApi.thread(turnId, type)).turns.at(-1);
          const t = last == null ? '' : turnSpeechText((await convoApi.turn(last)).messages);
          if (t) this._notifyBackground(t);
        } catch (err) {
          console.warn('[Session] Background notification read failed:', turnId, type, err);
        }
      }
    },

    async requestStop(
      target: number | DelegateRef,
      type: string = ConfigType.USER,
    ): Promise<void> {
      if (typeof target === 'object') {
        if (!(await this._stop(target, type))) return;
        clearLiveTurn(target.channel, target.thread_id);
        await refetchDelegate(target.thread_id, target.channel, { force: true });
        return;
      }

      const box = threadKey(target, type);
      if (_stopping.has(box)) return;
      _stopping.add(box);
      try {
        const drafts = useDraftsStore();
        const draft = drafts.open(box);
        const scope = resolveScopeContainer(target, type);
        const copy = scope && getTurnEl(target, type, scope);
        const dropped = copy?.querySelector('[data-dropped-on-cancel]') ? lastUserText(copy) : null;

        const outcome = await this._stop(target, type);
        if (!outcome) return;

        if (dropped != null && outcome === 'cancelled') {
          const { blocks, text } = parseQuoteBlocks(dropped === FILE_PLACEHOLDER ? '' : dropped);
          drafts.giveBack(draft, { text, blocks, files: [] });
        }
        clearSendEcho(target, type);

        await reconcileCancelledTurn(target, type);
      } finally {
        _stopping.delete(box);
      }
    },

    async _stop(target: number | DelegateRef, type: string): Promise<StopOutcome | null> {
      try {
        const ack = await convoApi.stop(target, type);
        return ack.cancelled ? 'cancelled' : 'ended';
      } catch (err) {
        console.error('[Session] Stop failed:', err);
        return await this._stoppedAnyway(target, type);
      }
    },

    async _stoppedAnyway(target: number | DelegateRef, type: string): Promise<StopOutcome | null> {
      try {
        const block = typeof target === 'number'
          ? await convoApi.thread(target, type)
          : await convoApi.delegateThread(target.thread_id, target.channel);
        if (block.working) return null;
        return block.cancelled ? 'cancelled' : 'ended';
      } catch (err) {
        console.error('[Session] Stop re-read failed:', err);
        return null;
      }
    },

    async loadRecentConversation(): Promise<void> {
      if (!this._loadRecentCallback || this.historyLoading) return;
      this.historyLoading = true;

      try {
        await this._loadRecentCallback();
      } catch (err) {
        if (err instanceof AuthError) {
          this._onAuthFailure?.();
        } else {
          console.error('[Session] Failed to load thread list:', err);
        }
      } finally {
        this.historyLoading = false;
      }
    },

    registerHistoryLoader(cb: () => Promise<void>): void {
      this._loadRecentCallback = cb;
    },

    openThreadPanel(turnId: number, type: string): void {
      this.panelDelegate = null;
      this.panelDelegateTitle = '';
      if (this.panelThreadId !== turnId || this.panelType !== type) this.panelTitle = '';
      this.panelThreadId = turnId;
      this.panelType = type;
      this.newThreadProject = null;
      if (turnId === NEW_THREAD_ID) return;
      setTurnDone(turnId, type, false);
      void convoApi.markThreadRead(turnId, type).catch((err: unknown) => {
        console.warn('[Session] Marking thread read failed:', turnId, type, err);
      });
    },

    openNewThread(projectId: number | null): void {
      this.openThreadPanel(NEW_THREAD_ID, ConfigType.USER);
      this.newThreadProject = projectId;
    },

    openDelegatePanel(ref: DelegateRef, title = ''): void {
      this.panelDelegateTitle = title;
      this.panelDelegate = { channel: ref.channel, thread_id: ref.thread_id };
    },

    closeDelegatePanel(): void {
      this.panelDelegate = null;
      this.panelDelegateTitle = '';
    },

    closeThreadPanel(): void {
      this.panelThreadId = null;
      this.panelTitle = '';
      this.panelDelegate = null;
      this.panelDelegateTitle = '';
      this.newThreadProject = null;
    },

    showList(archived: boolean): void {
      this.listArchived = archived;
    },

    async refreshArchivedCount(): Promise<void> {
      try {
        this.archivedCount = (await convoApi.threads(1, 0, undefined, ConfigType.USER, true)).total;
      } catch (err) {
        console.warn('[Session] Archived count read failed — the last one stays:', err);
      }
    },

    async setThreadArchived(turnId: number, type: string, archived: boolean): Promise<void> {
      const wasWorking = isTurnWorking(turnId, type);
      if (!(await this._fileThread(turnId, type, archived))) return;
      if (!archived) return;
      if (wasWorking) await reconcileCancelledTurn(turnId, type);
      if (turnId === this.panelThreadId && type === this.panelType) {
        this.closeThreadPanel();
        this.listArchived = false;
      }
    },

    async _fileThread(turnId: number, type: string, archived: boolean): Promise<boolean> {
      try {
        await convoApi.archive(turnId, archived, type);
      } catch (err) {
        console.error('[Session] Archive change failed:', err);
        return false;
      }
      void this.refreshArchivedCount();
      await this._rereadThread(turnId, type);
      return true;
    },

    async deleteThread(turnId: number, type: string): Promise<boolean> {
      try {
        await convoApi.deleteThread(turnId, type);
      } catch (err) {
        console.error('[Session] Delete failed:', err);
        return false;
      }
      removeTurn(turnId, type);
      void this.refreshArchivedCount();
      return true;
    },

    async forkThread(turnId: number, type: string): Promise<number | null> {
      let forked: { id: number; turn_id: number; type: string };
      try {
        forked = await convoApi.forkThread(turnId, type);
      } catch (err) {
        console.error('[Session] Fork failed:', err);
        return null;
      }
      this.listArchived = false;
      await this.loadRecentConversation();
      this.openThreadPanel(forked.turn_id, forked.type || type);
      return forked.turn_id;
    },

    requestRename(): void {
      this.renameTick += 1;
    },

    async setThreadProject(turnId: number, type: string, projectId: number | null): Promise<boolean> {
      try {
        await convoApi.setProject(turnId, projectId, type);
      } catch (err) {
        console.error('[Session] Project change failed:', err);
        return false;
      }
      await this._rereadThread(turnId, type);
      return true;
    },

    async renameThread(turnId: number, type: string, name: string): Promise<boolean> {
      try {
        await convoApi.rename(turnId, name, type);
      } catch (err) {
        console.error('[Session] Rename failed:', err);
        return false;
      }
      await this._rereadThread(turnId, type);
      return true;
    },

    async _rereadThread(turnId: number, type: string): Promise<void> {
      const ticket = nextTicket();
      try {
        upsertTurnToSurfaces(await convoApi.thread(turnId, type), type, { ticket });
      } catch (err) {
        console.warn('[Session] Re-read after a thread change failed — the list catches up on its next read:', err);
      }
    },

    openSearch(): void {
      this.searchOpen = true;
    },
    closeSearch(): void {
      this.searchOpen = false;
    },

    openSchedulerDock(): void {
      this.schedulerDockOpen = true;
    },
    closeSchedulerDock(): void {
      this.schedulerDockOpen = false;
    },

    _notifyBackground(content: string): void {
      if (document.hasFocus()) return;
      const plain = extractText(content);
      if (plain) useNotificationsStore().pushBackground(plain);
    },
  },
});
