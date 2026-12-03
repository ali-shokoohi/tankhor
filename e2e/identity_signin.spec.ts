import type { Page } from '@playwright/test';
import { identityTest as test, expect } from './fixtures';

async function sendFromAccount(page: Page, origin: string) {
  await page.goto(`${origin}/account`);
  await expect(page.locator('#identity-account')).toHaveCount(0);
  await page.locator('input[name=phone]').fill('09120000017');
  const sent = page.waitForResponse((response) =>
    response.url() === `${origin}/sign-in/send` && response.request().method() === 'POST');
  await page.locator('form[action="/sign-in/send"] button').click();
  return (await sent).status();
}

async function verifyCapturedCode(page: Page, origin: string, code: string | undefined) {
  expect(Boolean(code && /^\d{6}$/.test(code)), 'receiver captured six digits').toBe(true);
  await page.locator('input[name=code]').fill(code!);
  await page.locator('form[action="/sign-in/verify"] button').click();
  await expect(page).toHaveURL(`${origin}/account`);
  await expect(page.locator('#identity-account h1')).toBeVisible();
  await page.reload();
  await expect(page.locator('#identity-account h1')).toBeVisible();
}

test('accepted_primary_code_signs_user_in_without_secondary', async ({ page, identityApp }) => {
  expect(await sendFromAccount(page, identityApp.origin)).toBe(200);
  const primary = identityApp.takeSubmission('primary');
  expect(!identityApp.takeSubmission('secondary')).toBe(true);
  await verifyCapturedCode(page, identityApp.origin, primary?.code);
  expect(!identityApp.takeSubmission('primary') && !identityApp.takeSubmission('secondary')).toBe(true);
});

test.describe('primary unavailable', () => {
  test.use({ identityOutcomes: { primary: 'unavailable', secondary: 'accepted' } });

  test('secondary_wire_code_signs_user_in_after_primary_5xx', async ({ page, identityApp }, info) => {
    let requests = 0;
    page.on('request', (request) => {
      if (request.method() === 'POST' && request.url() === `${identityApp.origin}/sign-in/send`) requests += 1;
    });
    expect(await sendFromAccount(page, identityApp.origin)).toBe(200);
    const primary = identityApp.takeSubmission('primary');
    const secondary = identityApp.takeSubmission('secondary');
    expect(primary?.transport).toBe(info.project.name === 'real' ? 'form' : 'fake');
    expect(secondary?.transport).toBe(info.project.name === 'real' ? 'json' : 'fake');
    expect(secondary?.code === primary?.code, 'same challenge across providers').toBe(true);
    await verifyCapturedCode(page, identityApp.origin, secondary?.code);
    expect(requests).toBe(1);
    expect(!identityApp.takeSubmission('primary') && !identityApp.takeSubmission('secondary')).toBe(true);
  });
});

test.describe('neither provider available', () => {
  test.use({ identityOutcomes: { primary: 'unavailable', secondary: 'unavailable' } });

  test('both_failed_submissions_allow_wait_or_cancel_without_access', async ({ page, identityApp }) => {
    expect(await sendFromAccount(page, identityApp.origin)).toBe(503);
    expect(Boolean(identityApp.takeSubmission('primary') && identityApp.takeSubmission('secondary'))).toBe(true);
    await expect(page.locator('[role=alert][data-error=send-failed]')).toBeVisible();
    await expect(page.locator('[data-retry-seconds]')).toBeVisible();
    await expect(page.locator('input[name=code]')).toHaveCount(0);
    await page.locator('form[action="/sign-in/resend"] button').click();
    await expect(page.locator('[role=alert][data-error=wait]')).toBeVisible();
    expect(!identityApp.takeSubmission('primary') && !identityApp.takeSubmission('secondary')).toBe(true);
    await page.locator('form[action="/sign-in/cancel"] button').click();
    await expect(page.locator('#identity-signin form[action="/sign-in/cancel"]')).toHaveCount(0);
    await expect(page.locator('#identity-account')).toHaveCount(0);
    await page.goto(`${identityApp.origin}/account`);
    await expect(page.locator('input[name=phone]')).toBeVisible();
  });
});

test.describe('primary result unknown', () => {
  test.use({ identityOutcomes: { primary: 'unknown', secondary: 'accepted' } });

  test('unknown_primary_keeps_code_entry_without_automatic_secondary', async ({ page, identityApp }) => {
    expect(await sendFromAccount(page, identityApp.origin)).toBe(200);
    const primary = identityApp.takeSubmission('primary');
    expect(Boolean(primary)).toBe(true);
    await expect(page.locator('input[name=code]')).toBeVisible();
    expect(!identityApp.takeSubmission('secondary')).toBe(true);
  });
});
