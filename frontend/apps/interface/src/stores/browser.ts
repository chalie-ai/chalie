import { defineStore } from 'pinia';
import { HttpError, ConfigType, readOrigin, useAsksStore } from '@chalie/shared';
import type { AskOrigin, HandoffAsk } from '@chalie/shared';
import { browser as browserApi } from '../api';
import type { BrowserHistoryAction, BrowserTab, BrowserTabList } from '../api/browser';

export interface PanelView {
  turnId: number | null;
  type: string;
}

export function originOnScreen(origin: AskOrigin, panel: PanelView): boolean {
  return panel.turnId === origin.thread_id && panel.type === origin.type;
}

function rawOnScreen(raw: unknown, panel: PanelView): boolean {
  const origin = readOrigin(raw);
  return origin != null && originOnScreen(origin, panel);
}

function listedHandoffs(tabs: BrowserTab[]): HandoffAsk[] {
  return useAsksStore().handoffs.filter((a) => tabs.some((t) => t.id === a.data.tab_id));
}

function isChalies(tab: BrowserTab): boolean {
  return tab.opener === 'chalie' || tab.origin != null;
}

let readPanelView: () => PanelView = () => ({ turnId: null, type: ConfigType.USER });

export function registerPanelView(read: () => PanelView): void {
  readPanelView = read;
}

function reportFailure(action: string, err: unknown): void {
  console.warn(`[Browser] Couldn't ${action}`, err);
}

function alreadyGone(err: unknown): boolean {
  return err instanceof HttpError && err.status === 404;
}

let refreshSeq = 0;

export const useBrowserStore = defineStore('browser', {
  state: () => ({
    open: false,
    tabs: [] as BrowserTab[],
    maxTabs: null as number | null,
    selectedTabId: null as string | null,
    listed: false,
    seenTabIds: [] as string[],
    seenHandoffIds: [] as string[],
  }),

  getters: {
    selectedTab(state): BrowserTab | null {
      return state.tabs.find((t) => t.id === state.selectedTabId) ?? null;
    },
    waiting(state): boolean {
      return listedHandoffs(state.tabs).length > 0;
    },
    full(state): boolean {
      return state.maxTabs != null && state.tabs.length >= state.maxTabs;
    },
    awayFrom(state): (panel: PanelView) => HandoffAsk[] {
      return (panel) =>
        listedHandoffs(state.tabs).filter(
          (a) => !(state.open && a.data.origin && originOnScreen(a.data.origin, panel)),
        );
    },
  },

  actions: {
    async refresh(): Promise<void> {
      const seq = ++refreshSeq;
      let listed: BrowserTabList;
      try {
        listed = await browserApi.tabs();
      } catch (err) {
        console.warn('[browser] tabs fetch failed:', err);
        return;
      }
      if (seq !== refreshSeq) return;
      this.tabs = listed.tabs;
      this.maxTabs = listed.max_tabs;
      this.showArrivals(readPanelView());
      this.reconcileSelection();
    },

    showArrivals(panel: PanelView): void {
      const opened = this.listed
        ? this.tabs.filter((t) => isChalies(t) && !this.seenTabIds.includes(t.id))
        : [];
      const handoffs = listedHandoffs(this.tabs);
      const asked = handoffs.filter(
        (a) => !this.seenHandoffIds.includes(a.ask_id) && a.data.origin && originOnScreen(a.data.origin, panel),
      );
      const shown = asked.at(-1)?.data.tab_id ?? opened.filter((t) => rawOnScreen(t.origin, panel)).at(-1)?.id;
      const quiet = opened.at(-1);
      if (shown) {
        this.open = true;
        this.selectedTabId = shown;
      } else if (quiet && !this.open) {
        this.selectedTabId = quiet.id;
      }
      this.listed = true;
      this.seenTabIds = this.tabs.map((t) => t.id);
      this.seenHandoffIds = handoffs.map((a) => a.ask_id);
    },

    reconcileSelection(): void {
      if (this.tabs.some((t) => t.id === this.selectedTabId)) return;
      const asks = useAsksStore();
      this.selectedTabId = (this.tabs.find((t) => asks.handoffOn(t.id)) ?? this.tabs[0])?.id ?? null;
    },

    openPanel(tabId?: string): void {
      this.open = true;
      if (tabId) {
        this.selectedTabId = tabId;
      } else {
        this.reconcileSelection();
        const asks = useAsksStore();
        const waiting = this.tabs.find((t) => asks.handoffOn(t.id));
        if (waiting && !(this.selectedTabId && asks.handoffOn(this.selectedTabId))) this.selectedTabId = waiting.id;
      }
      void this.refresh();
    },

    closePanel(): void {
      this.open = false;
    },

    select(tabId: string): void {
      this.selectedTabId = tabId;
    },

    async createTab(url?: string): Promise<BrowserTab | null> {
      let tab: BrowserTab;
      try {
        tab = await browserApi.open(url);
      } catch (err) {
        reportFailure('open a tab', err);
        void this.refresh();
        return null;
      }
      if (!this.tabs.some((t) => t.id === tab.id)) this.tabs.push(tab);
      this.selectedTabId = tab.id;
      void this.refresh();
      return tab;
    },

    async closeTab(tabId: string): Promise<void> {
      try {
        await browserApi.close(tabId);
      } catch (err) {
        if (!alreadyGone(err)) {
          reportFailure('close the tab', err);
          return;
        }
      }
      this.tabs = this.tabs.filter((t) => t.id !== tabId);
      this.reconcileSelection();
      void this.refresh();
    },

    async navigate(tabId: string, url: string): Promise<void> {
      try {
        await browserApi.navigate(tabId, url);
      } catch (err) {
        reportFailure('open that address', err);
      }
    },

    async goHistory(tabId: string, action: BrowserHistoryAction): Promise<void> {
      try {
        await browserApi.history(tabId, action);
      } catch (err) {
        reportFailure(action === 'reload' ? 'reload the page' : `go ${action}`, err);
      }
    },

    async proceed(tabId: string): Promise<void> {
      const tab = this.tabs.find((t) => t.id === tabId);
      const refused = tab?.certificate_error;
      if (!tab || !refused) return;
      refreshSeq++;
      tab.certificate_error = null;
      try {
        await browserApi.proceed(tabId, refused.host, refused.port);
      } catch (err) {
        reportFailure('open the site', err);
      }
      void this.refresh();
    },

    patchTab(tabId: string, url: string, title: string): void {
      const tab = this.tabs.find((t) => t.id === tabId);
      if (!tab) return;
      tab.url = url;
      tab.title = title;
    },
  },
});
