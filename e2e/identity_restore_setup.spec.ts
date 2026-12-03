import type { Page } from '@playwright/test';
import type { IdentityFixture } from './backend';
import { restoreTest as test, expect } from './fixtures';

const day = 86_400_000;
const userCookie = '__Host-tankhor_user_session';

async function signIn(page: Page, app: IdentityFixture) {
  await page.goto(`${app.origin}/sign-in`);
  await page.locator('input[name=phone]').fill('09120000051');
  await page.locator('form[action="/sign-in/send"] button').click();
  const code = page.locator('input[name=code]');
  await expect(code).toBeVisible();
  const submission = app.takeSubmission('primary');
  expect(Boolean(submission && /^\d{6}$/.test(submission.code)), 'received a synthetic primary code').toBe(true);
  await code.fill(submission!.code);
  await page.locator('form[action="/sign-in/verify"] button').click();
  await expect(page).toHaveURL(`${app.origin}/account`);
  await expect(page.locator('#identity-account h1')).toBeVisible();
}

test('restore_fixture_establishes_two_valid_browsers_then_freezes_deadline', async ({ browser, identityApp }) => {
  expect(typeof identityApp.beginDeletion, 'guarded restore fixture control').toBe('function');
  const a = await browser.newContext();
  const b = await browser.newContext();
  try {
    const pageA = await a.newPage();
    const pageB = await b.newPage();
    await signIn(pageA, identityApp);
    await signIn(pageB, identityApp);
    const { origin } = identityApp;
    const cookieA = (await a.cookies(origin)).find(({ name }) => name === userCookie);
    const cookieB = (await b.cookies(origin)).find(({ name }) => name === userCookie);
    expect(Boolean(cookieA && cookieB && cookieA.value !== cookieB.value), 'two independent sessions').toBe(true);
    await pageB.reload();
    await expect(pageB.locator('#identity-account h1')).toBeVisible();

    const pending = await identityApp.beginDeletion(cookieA!.value, cookieB!.value);
    expect(pending.sameAccount).toBe(true);
    expect(pending.state).toBe('pending');
    expect(pending.generation).toBe(pending.previousGeneration + 1);
    expect(pending.deadline - pending.acceptedAt).toBe(30 * day);
    expect(pending.restoreAt - pending.acceptedAt).toBe(29 * day);
    expect(pending.sessionBExpiresAt).toBeGreaterThan(pending.restoreAt);
    expect(cookieB!.expires === -1 || cookieB!.expires * 1000 > pending.restoreAt,
      'the browser keeps its session cookie at the restore instant').toBe(true);
    expect((await b.cookies(origin)).find(({ name }) => name === userCookie)?.value === cookieB?.value,
      'B retained its previously working cookie').toBe(true);
  } finally {
    await Promise.all([a.close(), b.close()]);
  }
});
