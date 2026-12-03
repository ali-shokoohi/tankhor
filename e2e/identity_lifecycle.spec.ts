import type { BrowserContext, Page } from '@playwright/test';
import type { IdentityFixture } from './backend';
import { restoreTest as test, expect } from './fixtures';

const account = '#identity-account';
const sessionCookie = '__Host-tankhor_user_session';

async function signIn(page: Page, app: IdentityFixture) {
  await page.goto(`${app.origin}/sign-in`);
  await page.locator('input[name=phone]').fill('09120000051');
  await page.locator('form[action="/sign-in/send"] button').click();
  const field = page.locator('input[name=code]');
  await expect(field).toBeVisible();
  const submission = app.takeSubmission('primary');
  expect(Boolean(submission && /^\d{6}$/.test(submission.code)), 'received a new synthetic code').toBe(true);
  await field.fill(submission!.code);
  await page.locator('form[action="/sign-in/verify"] button').click();
  await expect(page).toHaveURL(`${app.origin}/account`);
  await expect(page.locator(`${account} h1`)).toBeVisible();
}

async function session(browser: BrowserContext, origin: string) {
  return (await browser.cookies(origin)).find((cookie) => cookie.name === sessionCookie)?.value;
}

test('day29_restore_only_verifying_browser_and_predeletion_cookie_stays_denied', async ({ browser, identityApp }) => {
  const a = await browser.newContext();
  const b = await browser.newContext();
  const { origin } = identityApp;
  try {
    const pageA = await a.newPage();
    const pageB = await b.newPage();
    await signIn(pageA, identityApp);
    await signIn(pageB, identityApp);
    const originalA = await session(a, origin);
    const originalB = await session(b, origin);
    expect(Boolean(originalA && originalB && originalA !== originalB), 'two independent sessions').toBe(true);

    await pageA.locator('a[href="/account/privacy"]').click();
    await expect(pageA.locator('#identity-privacy')).toBeVisible();
    await expect(pageA.locator('#identity-privacy a[href="/account/privacy"]')).toBeVisible();
    await expect(pageA.locator('form[action="/account/privacy/confirm"]')).toHaveCount(0);
    for (const page of [pageA, pageB]) {
      await page.goto(`${origin}/account`);
      await expect(page.locator(`${account} h1`)).toBeVisible();
    }
    expect(await session(a, origin) === originalA && await session(b, origin) === originalB,
      'balance refusal preserved both cookies').toBe(true);

    const pending = await identityApp.beginDeletion(originalA!, originalB!);
    expect(pending.sessionBExpiresAt).toBeGreaterThan(pending.restoreAt);
    await identityApp.advanceToRestore();
    await signIn(pageA, identityApp);
    const restoredA = await session(a, origin);
    expect(Boolean(restoredA && restoredA !== originalA), 'A received a new cookie').toBe(true);

    expect(await session(b, origin) === originalB, 'B keeps the unchanged, previously valid cookie').toBe(true);
    const protectedRequest = pageB.waitForRequest((request) => request.url() === `${origin}/account`);
    await pageB.goto(`${origin}/account`);
    const cookieHeader = (await (await protectedRequest).allHeaders()).cookie ?? '';
    expect(cookieHeader.split('; ').includes(`${sessionCookie}=${originalB}`),
      'B presented the unchanged cookie in the protected request').toBe(true);
    await expect(pageB).toHaveURL(`${origin}/sign-in`);
    await expect(pageB.locator(account)).toHaveCount(0);
    expect(await session(b, origin) === originalB, 'denial did not replace the cookie').toBe(true);

    await signIn(pageB, identityApp);
    expect(await session(b, origin) !== originalB, 'B received a new cookie after fresh verification').toBe(true);
    await pageA.reload();
    await expect(pageA.locator(`${account} h1`)).toBeVisible();
    expect(await session(a, origin) === restoredA, 'B’s fresh sign-in leaves A signed in').toBe(true);
    expect(await identityApp.restoredSameAccount(restoredA!), 'A restored the original account').toBe(true);
  } finally {
    await Promise.all([a.close(), b.close()]);
  }
});
