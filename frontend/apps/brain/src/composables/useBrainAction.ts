export function useBrainAction() {
  async function run<T>(
    fn: () => Promise<T>,
    opts: { failMsg: string },
  ): Promise<{ ok: true; data: T } | { ok: false; data?: undefined }> {
    try {
      const data = await fn();
      return { ok: true, data };
    } catch (e) {
      console.error(`[Brain] ${opts.failMsg}`, e);
      return { ok: false };
    }
  }

  return { run };
}
