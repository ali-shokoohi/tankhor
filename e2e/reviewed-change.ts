import {expect,type Page} from '@playwright/test';
import type {ConsoleFixture} from './backend';

export async function openReviewedChange(page: Page, consoleApp: ConsoleFixture) {
  // Reach the publish-ready change via delivered forms. Reload its document so
  // keyboard traversal starts on the page rather than on a test-selected element.
  await page.goto(consoleApp.origin+'/console/sign-in?lang=en');
  await page.locator('#sign-in-phone').fill('+989120000001');
  await page.locator('form[action$="/request-code"] button').click();
  await page.locator('#otp-phone').fill('+989120000001');
  await page.locator('#otp-code').fill(await consoleApp.nextCode());
  await page.locator('form[action$="/verify-code"] button').click();
  const totp = page.locator('form[action="/console/sign-in/totp"]');
  await totp.locator('[name=code]').fill('654322');
  await totp.locator('button').click();
  await page.goto(consoleApp.origin+'/console/settings/upload_max_mb?lang=en');
  await page.locator('#setting-value-input').fill('16');
  await page.locator('form[action$="/drafts"] button').click();
  await expect(page).toHaveURL(/\/console\/changes\/[\da-f-]+/);
  await page.locator('form[action$="/preview"] button').click();
  await expect(page.locator('.change-impact-details')).toBeVisible();
  await page.locator('form[action$="/approve"] button').click();
  const doc = await page.reload();
  expect(doc?.status()).toBe(200);
  const csp = doc!.headers()['content-security-policy'];
  expect(csp).toMatch(/(?:^|;\s*)script-src 'self'(?:;|$)/);
  expect(csp).not.toMatch(/'unsafe-inline'|'unsafe-eval'/);
  await expect(page.locator('form[action$="/publish"] [name=approval_id]')).not.toHaveValue('');
}

