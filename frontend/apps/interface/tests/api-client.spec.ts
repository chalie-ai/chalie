import { expect, test } from '@playwright/test';

test('backend readiness resolves through the typed ApiClient', async ({ page }) => {
  // LoadingOverlay polls GET /ready via the typed ApiClient; a running backend
  // answers ready, so the splash never shows.
  const ready = page.waitForResponse((r) => new URL(r.url()).pathname.endsWith('/ready'));
  await page.goto('/');
  const res = await ready;
  expect(res.status()).toBe(200);
  expect(await res.json()).toMatchObject({ ready: true });
  await expect(page.locator('#loadingOverlay')).toBeHidden();
});

test('unauthenticated API call is rejected (401)', async ({ page }) => {
  await page.goto('/');
  const status = await page.evaluate(async () => {
    const r = await fetch('/api/threads/all?limit=1', { credentials: 'omit' });
    return r.status;
  });
  // An instance with a credentials.json at its install root logs every
  // cookieless request straight back in, so that refusal cannot happen there.
  expect(status, 'cookieless request was not refused (credentials.json auto-login?)').toBe(401);
});
