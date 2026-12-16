import { defineStore } from 'pinia';
import type { AuthAccount } from '../types/account';

export const useAccountStore = defineStore('account', {
  state: () => ({
    account: null as AuthAccount | null,
  }),

  getters: {
    isMaster: (state): boolean => state.account?.is_master ?? false,
  },

  actions: {
    setAccount(account: AuthAccount | null): void {
      this.account = account;
    },
  },
});