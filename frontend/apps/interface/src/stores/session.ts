import { defineStore } from 'pinia';
import type { DelegateRef, WsPushEvent } from '@chalie/shared';
import { AuthError, ConfigType, getWebSocket, HttpError, useAsksStore } from '@chalie/shared';
import { extractText } from '../composables/useMarkup';
import { conversation as convoApi } from '../api/conversation';
import { dispatchDrift, refetchDelegate, refetchThread, registerSessionHooks } from '../utils/driftDispatcher';
import { reconcileCancelledTurn } from '../utils/cancelReconcile';
import { clearDelegateFeeds, clearLiveTurn } from '../utils/liveActTrail';
import { turnSpeechText } from '../utils/speech';
import { clearSendEcho, mountSendEcho } from '../utils/sendEcho';
import { showToast } from '../utils/toast';
import {
  getTurnEl,
  isTurnWorking,
  liveWorkingKeys,
  removeTurn,
  nextTicket,
  resolveScopeContainer,
  setTurnDone,
  setTurnWorking,
  upsertTurnToSurfaces,
} from '../utils/turnDom';
import { usePendingStore } from './pending';
import { useNotificationsStore } from './notifications';
import { registerPanelView, useBrowserStore } from './browser';
import { useVoiceTranscriptsStore } from './voiceTranscripts';
import { useCompactionStore } from './compaction';
import { useAgentsStore } from './agents';

let _initialized = false;
let _connectedOnce = false;

const FILE_PLACEHOLDER = '[File attached]';

export const NEW_THREAD_ID = -1;

const RENAME_FAILED = "Couldn't rename the thread.";
const RENAME_REFUSED = 'That name is too long. Try a shorter one.';

let _changeRefusal = '';

export const useSessionStore = defineStore('session', {
  state: () => ({
    _offlineWorking: new Set<string>(),
    _offlineSubtaskTurns: new Set<string>(),
    errorMessage: null as string | null,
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
        setErrorMessage: (message) => { this.errorMessage = message; },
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
          if (!Number.isNaN(turnId)) this._offlineWorking.add(`${type}:${turnId}`);
        }
        for (const key of this._offlineWorking) {
          const idx = key.indexOf(':');
          const type = key.slice(0, idx);
          const turnId = Number(key.slice(idx + 1));
          setTurnWorking(turnId, type, false);
        }
        for (const el of Array.from(document.querySelectorAll<HTMLElement>('[data-subtasks-running][data-thread-id][data-type]'))) {
          this._offlineSubtaskTurns.add(`${el.getAttribute('data-type')}:${el.getAttribute('data-thread-id')}`);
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

    async sendMessage(
      text: string,
      files: File[] = [],
      threadId: number | null = null,
      type: string = ConfigType.USER,
    ): Promise<void> {
      if (!text && !files.length) return;
      const body = text || FILE_PLACEHOLDER;
      if (threadId != null) mountSendEcho(body, threadId, type, files);
      const onFailure = (m: string): void => this._onSendFailure(m, threadId, type);
      const projectId = this.newThreadProject;
      const result = await getWebSocket().send(body, onFailure, files, threadId, type);
      if (threadId === NEW_THREAD_ID) clearSendEcho(threadId, type);
      if (threadId === NEW_THREAD_ID && result && !result.queued) {
        const stillOpen = this.panelThreadId === NEW_THREAD_ID && this.panelType === type;
        if (stillOpen && this.newThreadProject === projectId) this.openThreadPanel(result.thread_id, type);
        if (projectId != null) await this.setThreadProject(result.thread_id, type, projectId);
        return;
      }
      if (threadId == null || threadId === NEW_THREAD_ID) {
        if (!result) return;
        this.listArchived = false;
        showToast('New thread started.');
        return;
      }
      if (result?.queued) {
        await usePendingStore().refresh(type);
        clearSendEcho(threadId, type);
      }
    },

    _onSendFailure(message: string, threadId: number | null, type: string): void {
      if (threadId != null) clearSendEcho(threadId, type);
      this.errorMessage = message;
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
      target: number | DelegateRef | null = null,
      type: string = ConfigType.USER,
      dockScope: number | null = null,
      restoreText: string = '',
    ): Promise<void> {
      if (target != null && typeof target === 'object') {
        if (!(await this._stop(target, type, "Couldn't stop the subagent. Try again."))) return;
        clearLiveTurn(target.channel, target.thread_id);
        await refetchDelegate(target.thread_id, target.channel, { force: true });
        return;
      }

      const stopId = target != null && isTurnWorking(target, type) ? target : null;

      const dock = dockScope != null ? resolveScopeContainer(dockScope, type) : null;
      const copy = target != null && dock ? getTurnEl(target, type, dock) : null;
      const handBack = copy == null || copy.querySelector('[data-dropped-on-cancel]') != null;

      if (stopId != null && !(await this._stop(stopId, type, "Couldn't stop and undo. Try again."))) return;

      const text = restoreText === FILE_PLACEHOLDER ? '' : restoreText;

      if (stopId != null) {
        setTurnWorking(stopId, type, false);
        clearLiveTurn(type, stopId);
      }

      if (handBack) {
        document.dispatchEvent(
          new CustomEvent('session:turn-interrupted', { detail: { text, turnId: dockScope } }),
        );
      }
      if (dockScope != null) clearSendEcho(dockScope, type);

      if (stopId != null) {
        await reconcileCancelledTurn(stopId, type);
      }
    },

    async _stop(target: number | DelegateRef, type: string, failure: string): Promise<boolean> {
      try {
        await convoApi.stop(target, type);
      } catch (err) {
        console.error('[Session] Stop failed:', err);
        if (!(await this._stoppedAnyway(target, type))) {
          this.errorMessage = failure;
          return false;
        }
      }
      if (this.errorMessage === failure) this.errorMessage = null;
      return true;
    },

    async _stoppedAnyway(target: number | DelegateRef, type: string): Promise<boolean> {
      try {
        const block = typeof target === 'number'
          ? await convoApi.thread(target, type)
          : await convoApi.delegateThread(target.thread_id, target.channel);
        return !block.working;
      } catch (err) {
        console.error('[Session] Stop re-read failed:', err);
        return false;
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
      if (!(await this._fileThread(turnId, type, archived))) return;
      if (!archived) {
        showToast('Restored to your threads.', undefined, 4500);
        return;
      }
      if (turnId === this.panelThreadId && type === this.panelType) {
        this.closeThreadPanel();
        this.listArchived = false;
      }
      showToast('Thread archived.', () => void this._fileThread(turnId, type, false), 4500);
    },

    async _fileThread(turnId: number, type: string, archived: boolean): Promise<boolean> {
      const failure = archived ? "Couldn't archive the thread." : "Couldn't restore the thread.";
      try {
        await convoApi.archive(turnId, archived, type);
      } catch (err) {
        console.error('[Session] Archive change failed:', err);
        _changeRefusal = err instanceof HttpError && err.status === 409 && err.error ? err.error : failure;
        this.errorMessage = _changeRefusal;
        return false;
      }
      if (this.errorMessage === _changeRefusal) this.errorMessage = null;
      void this.refreshArchivedCount();
      await this._rereadThread(turnId, type);
      return true;
    },

    async deleteThread(turnId: number, type: string): Promise<boolean> {
      const failure = "Couldn't delete the thread.";
      try {
        await convoApi.deleteThread(turnId, type);
      } catch (err) {
        console.error('[Session] Delete failed:', err);
        _changeRefusal = err instanceof HttpError && err.error ? err.error : failure;
        this.errorMessage = _changeRefusal;
        return false;
      }
      if (this.errorMessage === _changeRefusal) this.errorMessage = null;
      removeTurn(turnId, type);
      if (turnId === this.panelThreadId && type === this.panelType) {
        this.closeThreadPanel();
      }
      void this.refreshArchivedCount();
      showToast('Thread deleted.', undefined, 4500);
      return true;
    },

    async forkThread(turnId: number, type: string): Promise<number | null> {
      const failure = "Couldn't fork the thread.";
      let forked: { id: number; turn_id: number; type: string };
      try {
        forked = await convoApi.forkThread(turnId, type);
      } catch (err) {
        console.error('[Session] Fork failed:', err);
        _changeRefusal = err instanceof HttpError && err.error ? err.error : failure;
        this.errorMessage = _changeRefusal;
        return null;
      }
      if (this.errorMessage === _changeRefusal) this.errorMessage = null;
      this.listArchived = false;
      await this.loadRecentConversation();
      this.openThreadPanel(forked.turn_id, forked.type || type);
      return forked.turn_id;
    },

    requestRename(): void {
      this.renameTick += 1;
    },

    async setThreadProject(turnId: number, type: string, projectId: number | null): Promise<boolean> {
      const failure = "Couldn't move the thread.";
      try {
        await convoApi.setProject(turnId, projectId, type);
      } catch (err) {
        console.error('[Session] Project change failed:', err);
        _changeRefusal = err instanceof HttpError && err.error ? err.error : failure;
        this.errorMessage = _changeRefusal;
        return false;
      }
      if (this.errorMessage === _changeRefusal) this.errorMessage = null;
      await this._rereadThread(turnId, type);
      return true;
    },

    async renameThread(turnId: number, type: string, name: string): Promise<boolean> {
      try {
        await convoApi.rename(turnId, name, type);
      } catch (err) {
        console.error('[Session] Rename failed:', err);
        this.errorMessage = err instanceof HttpError && err.status === 422 ? RENAME_REFUSED : RENAME_FAILED;
        return false;
      }
      if (this.errorMessage === RENAME_FAILED || this.errorMessage === RENAME_REFUSED) this.errorMessage = null;
      await this._rereadThread(turnId, type);
      return true;
    },

    dismissRenameError(): void {
      if (this.errorMessage === RENAME_FAILED || this.errorMessage === RENAME_REFUSED) this.errorMessage = null;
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
