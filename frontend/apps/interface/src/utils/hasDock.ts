import type { InjectionKey, Ref } from 'vue';

/** Whether the surrounding panel has an input dock, and so a TTS player. */
export const HAS_DOCK: InjectionKey<Readonly<Ref<boolean>>> = Symbol('hasDock');
