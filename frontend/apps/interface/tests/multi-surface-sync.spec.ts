import { expect, test } from '@playwright/test';

// Multi-surface sync feature test. A Chalie instance is single-user, but that one
// user may have the interface open on several surfaces at once (e.g. phone +
// laptop). Both load the real interface; each opens its OWN /ws connection to the
// single broadcast channel. Driving a real turn from surface A must keep surface
// B in sync, per the broadcast model:
//   1. A message sent on A's thread list starts one thread, whose row shows
//      exactly once on A AND on B (B never typed anything — the broadcast
//      delivers it).
//   2. With the thread open on both, the message shows once on each, and
//      Chalie's reply fans out and renders as a Chalie bubble on BOTH surfaces.
// No mocks; two real browser contexts, two real sockets, and the configured LLM
// provider answers for real on the instance under test.
//
// The instance is long-lived and single-user, so the conversation may already
// hold history (and may run more than once). To stay immune to that — and to
// prove THIS turn rather than any historical one — every assertion keys off a
// per-run unique token carried in the prompt: the user message contains it, and
// the model is asked to echo it back, so the reply contains it too. Matching that
// token isolates exactly the one message and one reply this run produced.

test('a message sent on one surface renders on every open surface, and so does Chalie’s reply', async ({
  context,
  page,
}) => {
  test.setTimeout(120_000); // a real LLM round-trip can take a while

  const surfaceA = page; // the surface that sends
  const surfaceB = await context.newPage(); // a second open surface (same user)

  await surfaceA.goto('/');
  await surfaceB.goto('/');
  await expect(surfaceA.locator('#loadingOverlay')).toBeHidden({ timeout: 15_000 });
  await expect(surfaceB.locator('#loadingOverlay')).toBeHidden({ timeout: 15_000 });

  // Per-run unique token. The prompt both carries it (→ the user bubble) and asks
  // the model to echo it (→ the reply bubble), so every assertion below targets
  // exactly this turn's message and reply, never anything already in history.
  const token = `sync${Date.now().toString(36)}`;
  const prompt = `Reply with exactly this word and nothing else: ${token}`;
  const rowWithToken = (p = surfaceA) => p.locator('.thread-row').filter({ hasText: token });
  const userWithToken = (p = surfaceA) =>
    p.locator('.thread-panel .user-message').filter({ hasText: token });
  const chalieWithToken = (p = surfaceA) =>
    p.locator('.thread-panel .speech-form--chalie').filter({ hasText: token });

  await surfaceA.locator('#chatInput').fill(prompt);
  await surfaceA.locator('button.btn-action--send').click();

  // The new thread's row lands on A, and on B — which never typed anything —
  // delivered purely by the broadcast on the shared channel.
  await expect(rowWithToken(surfaceA)).toHaveCount(1, { timeout: 15_000 });
  await expect(rowWithToken(surfaceB)).toHaveCount(1, { timeout: 15_000 });

  // Both rows have rendered, so every frame for the thread's start has reached
  // both sockets. Let the renders flush, then assert each list still shows
  // EXACTLY one row for it: a duplicate render would surface here as a 2.
  await surfaceA.waitForTimeout(1_000);
  await expect(rowWithToken(surfaceA)).toHaveCount(1);
  await expect(rowWithToken(surfaceB)).toHaveCount(1);

  // Open the thread on both surfaces: each shows the message once.
  await rowWithToken(surfaceA).click();
  await rowWithToken(surfaceB).click();
  await expect(userWithToken(surfaceA)).toHaveCount(1);
  await expect(userWithToken(surfaceB)).toHaveCount(1);

  // Chalie's reply (echoing the token) fans out over the one channel: it lands as
  // a Chalie bubble on BOTH surfaces, not just whichever one initiated the turn.
  await expect(chalieWithToken(surfaceA)).toHaveCount(1, { timeout: 100_000 });
  await expect(chalieWithToken(surfaceB)).toHaveCount(1, { timeout: 100_000 });
});
