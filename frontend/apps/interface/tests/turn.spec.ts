import { expect, test } from '@playwright/test';

// End-to-end feature test: one entry point (clicking send in the real compose
// dock on the thread list) drives the whole hot path — a new thread, its row on
// the list, the WS turn, and the real backend's reply rendered as a Chalie
// bubble inside the opened thread. No mocks; the configured LLM provider
// answers for real. A per-run token keys every assertion to this run's thread,
// never one already in history.

test('a message sent from the thread list starts a thread, and opening it shows Chalie’s reply', async ({ page }) => {
  test.setTimeout(120_000); // a real LLM round-trip can take a while

  await page.goto('/');
  await expect(page.locator('#loadingOverlay')).toBeHidden({ timeout: 15_000 });

  const token = `pong${Date.now().toString(36)}`;
  await page.locator('#chatInput').fill(`Reply with exactly this word and nothing else: ${token}`);
  await page.locator('button.btn-action--send').click();

  // The send started a new thread: a toast says so and its row joins the list.
  await expect(page.locator('.chalie-toast')).toContainText('New thread started.');
  const row = page.locator('.thread-row').filter({ hasText: token });
  await expect(row).toHaveCount(1, { timeout: 15_000 });

  // Opening the row shows the thread: the user's message, then Chalie's reply.
  await row.click();
  const panel = page.locator('.thread-panel');
  await expect(panel.locator('.user-message')).toContainText(token);
  await expect(panel.locator('.speech-form--chalie').filter({ hasText: token })).toHaveCount(1, {
    timeout: 100_000,
  });
});
