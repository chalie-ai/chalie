export interface ChalieEventMap {
  'chalie:speak-message': { transcriptId: number; dockScope: number | null };
  'chalie:voice-transcript': { text: string };
  'chalie:attention': Record<string, unknown>;
}

export function emit<K extends keyof ChalieEventMap>(
  type: K,
  detail: ChalieEventMap[K],
): void {
  document.dispatchEvent(new CustomEvent(type, { detail }));
}

export function on<K extends keyof ChalieEventMap>(
  type: K,
  handler: (detail: ChalieEventMap[K]) => void,
): () => void {
  const listener = (e: Event) => {
    handler((e as CustomEvent<ChalieEventMap[K]>).detail);
  };
  document.addEventListener(type, listener);
  return () => document.removeEventListener(type, listener);
}
