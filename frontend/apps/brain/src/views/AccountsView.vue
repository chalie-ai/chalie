<script setup lang="ts">
import { Avatar, Icon, LoadingSkeleton, useAsyncResource } from '@chalie/shared';
import { computed } from 'vue';
import { RouterLink, useRouter } from 'vue-router';
import type { Account } from '../api/accounts';
import { accounts } from '../api/accounts';
import { apiErrorMessage } from '../api/http';

const router = useRouter();

const {
  data: accountsData,
  loading,
  error: loadError,
} = useAsyncResource(() => accounts.list(), { initial: [] as Account[] });

const visibleError = computed(() =>
  loadError.value !== null ? apiErrorMessage(loadError.value, 'Failed to load accounts') : null,
);

function rowLink(
  account: Account,
): { name: 'profile' } | { name: 'account'; params: { id: string | number } } {
  if (account.is_master) return { name: 'profile' };
  return { name: 'account', params: { id: account.id } };
}

function displayName(account: Account): string {
  return account.name || account.username;
}

function openCreate(): void {
  router.push({ name: 'account-new' });
}
</script>

<template>
  <div class="panel-header">
    <h2>Accounts</h2>
    <button
      type="button"
      class="add-btn"
      aria-label="Add account"
      title="Add account"
      @click="openCreate"
    >
      <Icon name="plus" :size="16" />
    </button>
  </div>

  <p class="panel-desc">
    Everyone here shares this Chalie's providers, MCP servers, skills and files. Threads, memories,
    connections, lists, schedules, policies and personality are each person's own.
  </p>

  <p v-if="visibleError" class="page-error" role="alert">{{ visibleError }}</p>

  <LoadingSkeleton v-if="loading" class="loading" :rows="4" />

  <template v-else>
    <RouterLink
      v-for="account in accountsData"
      :key="account.id"
      :to="rowLink(account)"
      class="account-card"
      :class="{ 'account-card--inactive': !account.active }"
    >
      <Avatar :user-id="Number(account.id)" :avatar="account.avatar" :size="32" />
      <div class="account-info">
        <div class="account-name">{{ displayName(account) }}</div>
        <div v-if="account.name && account.name !== account.username" class="account-username">
          {{ account.username }}
        </div>
      </div>
      <div v-if="account.is_master" class="account-chips">
        <span class="badge badge-muted">Master</span>
      </div>
      <span class="account-chevron"><Icon name="chevron-right" :size="16" /></span>
    </RouterLink>
  </template>
</template>

<style scoped>
.page-error { color: var(--deny-text); margin: 0 0 var(--space-md); font-size: var(--fs-body); }

.account-card {
  display: flex;
  align-items: center;
  gap: var(--space-md);
  padding: var(--space-md);
  margin-bottom: var(--space-sm);
  border-radius: var(--radius-card);
  background: var(--surface);
  color: inherit;
  text-decoration: none;
}

.account-card--inactive { opacity: 0.5; }

.account-info { flex: 1; min-width: 0; }
.account-name { font-weight: 600; overflow-wrap: anywhere; }
.account-username { font-size: var(--fs-mono); color: var(--muted); overflow-wrap: anywhere; }
.account-chips { display: flex; gap: var(--space-xs); flex-wrap: wrap; }

.account-chevron { flex-shrink: 0; display: flex; color: var(--muted); }
</style>