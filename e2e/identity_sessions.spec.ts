import type { Page } from '@playwright/test';
import type { IdentityFixture } from './backend';
import { identityTest as test, expect } from './fixtures';

const account = '#identity-account';
const sessionCookie = '__Host-tankhor_user_session';

async function signIn(page: Page, app: IdentityFixture) {
  await page.goto(`${app.origin}/sign-in`);
  await page.locator('input[name=phone]').fill('09120000021');
  await page.locator('form[action="/sign-in/send"] button').click();
  const codeField = page.locator('input[name=code]');
  await expect(codeField).toBeVisible();
  const submission = app.takeSubmission('primary');
  expect(Boolean(submission && /^\d{6}$/.test(submission.code)), 'captured a primary OTP').toBe(true);
  expect(Boolean(app.takeSubmission('secondary'))).toBe(false);
  await codeField.fill(submission!.code);
  await page.locator('form[action="/sign-in/verify"] button').click();
  await expect(page).toHaveURL(`${app.origin}/account`);
  await expect(page.locator(`${account} h1`)).toBeVisible();
}

async function session(page: Page, origin: string) {
  return (await page.context().cookies(origin)).find((cookie) => cookie.name === sessionCookie)?.value;
}

for (const javaScriptEnabled of [false, true]) {
  const mode = javaScriptEnabled ? 'enhanced' : 'full-page';
  test(`identity_sessions_signout_preserves_other_browser (${mode})`, async ({ browser, identityApp }) => {
    const a = await browser.newContext({ javaScriptEnabled });
    const b = await browser.newContext({ javaScriptEnabled });
    try {
      const pageA = await a.newPage();
      const pageB = await b.newPage();
      const { origin } = identityApp;
      await signIn(pageA, identityApp);
      const originalA = await session(pageA, origin);
      await signIn(pageB, identityApp);
      const originalB = await session(pageB, origin);
      expect(Boolean(originalA && originalB && originalA !== originalB), 'independent sessions').toBe(true);
      await pageA.reload();
      await expect(pageA.locator(`${account} h1`)).toBeVisible();
      expect(await session(pageA, origin) === originalA, 'second sign-in preserves the first cookie').toBe(true);

      const revoked = pageA.waitForResponse((response) => response.url() === `${origin}/account/sign-out`
        && response.request().method() === 'POST');
      await pageA.locator('form[action="/account/sign-out"] button').click();
      expect((await revoked).status()).toBe(javaScriptEnabled ? 200 : 303);
      await expect(pageA).toHaveURL(`${origin}/sign-in`);
      expect(Boolean(await session(pageA, origin)), 'presented cookie was cleared').toBe(false);
      await pageA.goto(`${origin}/account`);
      await expect(pageA).toHaveURL(`${origin}/sign-in`);
      await expect(pageA.locator(account)).toHaveCount(0);

      await pageB.reload();
      await expect(pageB).toHaveURL(`${origin}/account`);
      await expect(pageB.locator(`${account} h1`)).toBeVisible();
      expect(await session(pageB, origin) === originalB, 'other browser retained its original cookie').toBe(true);
    } finally {
      await Promise.all([a.close(), b.close()]);
    }
  });
}
