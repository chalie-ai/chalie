import { ref } from 'vue';
import { defineStore } from 'pinia';

export interface CompactionNote {
  tokensSaved: number;
  afterId: number | null;
}

export const useCompactionStore = defineStore('compaction', () => {
  const running = ref<Record<string, true>>({});
  const notes = ref<Record<string, CompactionNote[]>>({});

  function keyOf(type: string, turnId: number): string {
    return `${type}:${turnId}`;
  }

  function start(type: string, turnId: number): void {
    running.value[keyOf(type, turnId)] = true;
  }

  function finish(type: string, turnId: number, note: CompactionNote | null): void {
    const key = keyOf(type, turnId);
    delete running.value[key];
    if (note) notes.value[key] = [...(notes.value[key] ?? []), note];
  }

  function isRunning(type: string, turnId: number | null): boolean {
    return turnId != null && running.value[keyOf(type, turnId)] === true;
  }

  function notesFor(type: string, turnId: number): CompactionNote[] {
    return notes.value[keyOf(type, turnId)] ?? [];
  }

  function forgetNotes(): void {
    notes.value = {};
  }

  function forgetRunning(): void {
    running.value = {};
  }

  return { start, finish, isRunning, notesFor, forgetNotes, forgetRunning };
});
