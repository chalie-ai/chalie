import { ref } from 'vue';
import { defineStore } from 'pinia';
import { skills as skillsApi } from '../api/skills';

export const useSkillsStore = defineStore('skills', () => {
  const names = ref<Set<string>>(new Set<string>());

  let inFlight: Promise<void> | null = null;
  let loaded = false;

  function load(): Promise<void> {
    inFlight ??= skillsApi
      .all()
      .then((rows) => {
        names.value = new Set(rows.map((row) => row.name.toLowerCase()));
        loaded = true;
      })
      .catch((err: unknown) => {
        console.error('[Skills] Load failed:', err);
      })
      .finally(() => {
        inFlight = null;
      });
    return inFlight;
  }

  function ensureLoaded(): Promise<void> {
    if (loaded) return Promise.resolve();
    return load();
  }

  return { names, load, ensureLoaded };
});
