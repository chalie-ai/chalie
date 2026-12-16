import { type AsyncResource, useAsyncResource } from '@chalie/shared';

export function useBrainResource<T>(
  fetcher: () => Promise<T>,
  opts: { initial: T; failMsg: string; immediate?: boolean },
): AsyncResource<T> {
  return useAsyncResource(fetcher, {
    initial: opts.initial,
    immediate: opts.immediate,
    onError: (e) => console.error(`[Brain] ${opts.failMsg}`, e),
  });
}
