import { ref } from 'vue';
import { defineStore } from 'pinia';
import type { AuthAccount } from '@chalie/shared';

export const useAuthStore = defineStore('auth', () => {
  const account = ref<AuthAccount | null>(null);

  function setAccount(next: AuthAccount | null): void {
    account.value = next;
  }

  return { account, setAccount };
});