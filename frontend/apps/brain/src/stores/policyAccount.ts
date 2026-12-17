import { defineStore } from 'pinia';

export const usePolicyAccountStore = defineStore('brain-policy-account', {
  state: () => ({
    selected: null as number | null,
  }),

  actions: {
    setSelected(id: number | null): void {
      this.selected = id;
    },
  },
});