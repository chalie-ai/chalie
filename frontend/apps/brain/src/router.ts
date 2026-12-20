import { createRouter, createWebHistory } from 'vue-router';
import { AuthError, HttpError } from '@chalie/shared';
import { system } from './api/system';

import ProvidersView from './views/ProvidersView.vue';
import CognitionView from './views/CognitionView.vue';
import SchedulerView from './views/SchedulerView.vue';
import ListsView from './views/ListsView.vue';
import AccountsView from './views/AccountsView.vue';
import CapabilitiesView from './views/CapabilitiesView.vue';
import PoliciesView from './views/PoliciesView.vue';
import McpView from './views/McpView.vue';
import ImportExportView from './views/ImportExportView.vue';
import SystemView from './views/SystemView.vue';
import ProfileView from './views/ProfileView.vue';

import MemorySub from './views/cognition/MemorySub.vue';
import ToolsSub from './views/cognition/ToolsSub.vue';
import WorldSub from './views/cognition/WorldSub.vue';
import PersonalitySub from './views/cognition/PersonalitySub.vue';
import ErrorsSub from './views/cognition/ErrorsSub.vue';
import UsageSub from './views/cognition/UsageSub.vue';
import PoliciesChatSub from './views/policies/ChatSub.vue';
import PoliciesBackgroundSub from './views/policies/BackgroundSub.vue';
import PoliciesExternalSub from './views/policies/ExternalSub.vue';

export const router = createRouter({
  history: createWebHistory(import.meta.env.BASE_URL),
  routes: [
    { path: '/', redirect: '/providers' },

    {
      path: '/providers',
      name: 'providers',
      component: ProvidersView,
      meta: { masterOnly: true },
    },

    {
      path: '/cognition',
      name: 'cognition',
      component: CognitionView,
      redirect: '/cognition/memory',
      children: [
        { path: 'memory', name: 'cognition-memory', component: MemorySub },
        { path: 'tools', name: 'cognition-tools', component: ToolsSub },
        { path: 'world', name: 'cognition-world', component: WorldSub },
        { path: 'personality', name: 'cognition-personality', component: PersonalitySub },
        {
          path: 'errors',
          name: 'cognition-errors',
          component: ErrorsSub,
          meta: { masterOnly: true },
        },
        { path: 'usage', name: 'cognition-usage', component: UsageSub },
      ],
    },

    { path: '/scheduler', name: 'scheduler', component: SchedulerView },

    { path: '/lists', name: 'lists', component: ListsView },

    {
      path: '/accounts',
      name: 'accounts',
      component: AccountsView,
      meta: { masterOnly: true },
    },

    {
      path: '/accounts/new',
      name: 'account-new',
      component: ProfileView,
      meta: { masterOnly: true },
    },

    {
      path: '/accounts/:id',
      name: 'account',
      component: ProfileView,
      meta: { masterOnly: true },
    },

    { path: '/capabilities', name: 'capabilities', component: CapabilitiesView },

    {
      path: '/policies',
      name: 'policies',
      component: PoliciesView,
      redirect: '/policies/chat',
      meta: { masterOnly: true },
      children: [
        { path: 'chat', name: 'policies-chat', component: PoliciesChatSub },
        { path: 'background', name: 'policies-background', component: PoliciesBackgroundSub },
        {
          path: 'external',
          name: 'policies-external',
          component: PoliciesExternalSub,
          meta: { masterOnly: true },
        },
      ],
    },

    { path: '/mcp', name: 'mcp', component: McpView, meta: { masterOnly: true } },
    {
      path: '/import-export',
      name: 'import-export',
      component: ImportExportView,
      meta: { masterOnly: true },
    },
    { path: '/system', name: 'system', component: SystemView, meta: { masterOnly: true } },

    { path: '/profile', name: 'profile', component: ProfileView },

    { path: '/:pathMatch(.*)*', redirect: '/providers' },
  ],
});

let _gateRedirected = false;
export function authGateRedirected(): boolean {
  return _gateRedirected;
}

function hardRedirect(to: string): false {
  _gateRedirected = true;
  window.location.replace(to);
  return false;
}

function redirectToLogin(): false {
  return hardRedirect(
    '/login/?next=' + encodeURIComponent(window.location.pathname + window.location.search),
  );
}

router.beforeEach(async (to) => {
  const { useShellStore } = await import('./stores/shell');
  const { useAccountStore, useThemeStore } = await import('@chalie/shared');
  const shell = useShellStore();
  const accounts = useAccountStore();

  let status;
  try {
    status = await system.authStatus();
  } catch (err) {
    if (err instanceof AuthError) {
      return redirectToLogin();
    }
    if (err instanceof HttpError) {
      return hardRedirect('/on-boarding/');
    }
    return true;
  }

  const { has_master_account, has_session, has_providers, vault_state, account } = status;

  if (!has_master_account) {
    return hardRedirect('/on-boarding/');
  }
  if (!has_session || vault_state === 'locked') {
    return redirectToLogin();
  }

  accounts.setAccount(account ?? null);
  useThemeStore().apply(account?.theme ?? 'system');
  const isMaster = accounts.isMaster;

  if (to.meta.masterOnly && !isMaster) {
    if (to.redirectedFrom) {
      return { name: 'capabilities' };
    }
    return hardRedirect('/');
  }

  if (to.name === 'account' && accounts.account && String(to.params.id) === String(accounts.account.id)) {
    return { name: 'profile' };
  }

  if (!has_providers) {
    if (!isMaster) {
      return hardRedirect('/');
    }
    shell.providersOnly = true;
    if (to.name !== 'providers') {
      return { name: 'providers' };
    }
  }

  return true;
});
