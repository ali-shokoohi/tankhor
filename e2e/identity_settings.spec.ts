// T079: account settings, ordinary phone-change proofs and the lost-number support
// direction rendered in isolated Chromium (fake and real projects).
import type { Page } from '@playwright/test';
import type { IdentityFixture } from './backend';
import { identityTest as test, expect } from './fixtures';

const account = '#identity-account';
const settings = '#identity-settings';

async function signIn(page: Page, app: IdentityFixture, phone = '09120000021') {
  await page.goto(`${app.origin}/sign-in`);
  await page.locator('input[name=phone]').fill(phone);
  await page.locator('form[action="/sign-in/send"] button').click();
  const codeField = page.locator('input[name=code]');
  await expect(codeField).toBeVisible();
  const submission = app.takeSubmission('primary');
  expect(Boolean(submission && /^\d{6}$/.test(submission.code)), 'captured a sign-in OTP').toBe(true);
  await codeField.fill(submission!.code);
  await page.locator('form[action="/sign-in/verify"] button').click();
  await expect(page).toHaveURL(`${app.origin}/account`);
  await expect(page.locator(`${account} h1`)).toBeVisible();
}

// A keyboard-activated submit: focus the real control chain and press Enter. Without a
// script the browser performs the full-page navigation (303 then GET); with htmx the POST
// stays an XHR whose answer is a panel fragment — never a whole document.
async function submitByKeyboard(page: Page, origin: string, action: string, javaScript: boolean) {
  await page.locator(`form[action="${action}"] select[name=locale]`).focus();
  await page.locator(`form[action="${action}"] select[name=theme]`).focus();
  const button = page.locator(`form[action="${action}"] button[type=submit]`);
  await button.focus();
  await expect(button).toBeFocused();
  if (javaScript) {
    const response = page.waitForResponse((r) => r.url() === `${origin}${action}` && r.request().method() === 'POST');
    await page.keyboard.press('Enter');
    expect((await (await response).text()).includes('<!doctype'), 'htmx answers a fragment').toBe(false);
  } else {
    const navigation = page.waitForNavigation();
    await page.keyboard.press('Enter');
    await navigation;
  }
}

for (const javaScriptEnabled of [false, true]) {
  const mode = javaScriptEnabled ? 'hx' : 'no-js';

  test(`identity_settings_keyboard_locale_and_theme_matrix (${mode})`, async ({ browser, identityApp }) => {
    const context = await browser.newContext({ javaScriptEnabled });
    try {
      const page = await context.newPage();
      await signIn(page, identityApp);
      await page.goto(`${identityApp.origin}/account/settings`);
      await expect(page.locator(`${settings} h1`)).toBeVisible();
      // Fresh identity account: preferences render with no profile data anywhere.
      expect((await page.content()).toLowerCase().includes('profile'), 'no profile surface').toBe(false);
      await expect(page.locator('html')).toHaveAttribute('lang', 'fa');
      await expect(page.locator('html')).toHaveAttribute('dir', 'rtl');
      await expect(page.locator('select[name=locale] option[value=en][selected]')).toHaveCount(0);

      // Keyboard save: English + dark. The saved state answers immediately; the hx panel
      // swap is re-read in full afterwards to prove the stored pair.
      await page.selectOption('select[name=locale]', 'en');
      await page.selectOption('select[name=theme]', 'dark');
      await submitByKeyboard(page, identityApp.origin, '/account/settings', javaScriptEnabled);
      await expect(page.locator(`${settings} select[name=theme] option[value=dark][selected]`)).toHaveCount(1);
      if (javaScriptEnabled) {
        await page.reload();
      }
      await expect(page.locator('html')).toHaveAttribute('lang', 'en');
      await expect(page.locator('html')).toHaveAttribute('dir', 'ltr');

      // The remaining themes round-trip, then Persian restores RTL.
      for (const theme of ['system', 'light']) {
        await page.selectOption('select[name=theme]', theme);
        await submitByKeyboard(page, identityApp.origin, '/account/settings', javaScriptEnabled);
        if (javaScriptEnabled) {
          await page.reload();
        }
        await expect(page.locator(`${settings} select[name=theme] option[value=${theme}][selected]`)).toHaveCount(1);
      }
      await page.selectOption('select[name=locale]', 'fa');
      await submitByKeyboard(page, identityApp.origin, '/account/settings', javaScriptEnabled);
      if (javaScriptEnabled) {
        await page.reload();
      }
      await expect(page.locator('html')).toHaveAttribute('lang', 'fa');
      await expect(page.locator('html')).toHaveAttribute('dir', 'rtl');
      await expect(page.locator(`${settings} select[name=locale] option[value=fa][selected]`)).toHaveCount(1);
    } finally {
      await context.close();
    }
  });
}

test('identity_settings_phone_change_requires_two_captured_proofs', async ({ browser, identityApp }) => {
  const context = await browser.newContext({ javaScriptEnabled: false });
  try {
    const page = await context.newPage();
    await signIn(page, identityApp);
    await page.goto(`${identityApp.origin}/account/phone`);
    await expect(page.locator('input[name=phone]')).toHaveCount(2);

    await page.locator('#identity-phone-old').fill('09120000021');
    await page.locator('form[action="/account/phone/send-old"] button').click();
    await page.locator('#identity-phone-new').fill('09120000022');
    await page.locator('form[action="/account/phone/send-new"] button').click();
    await expect(page.locator('#identity-phone-old-code')).toBeVisible();
    const old = identityApp.takeSubmission('primary');
    const fresh = identityApp.takeSubmission('primary');
    expect(Boolean(old && fresh && old.code !== fresh.code), 'two distinct captured proofs').toBe(true);

    // A mistyped code is refused without completing anything.
    const wrong = old!.code === '000000' ? '000001' : '000000';
    await page.locator('#identity-phone-old-code').fill(wrong);
    await page.locator('#identity-phone-new-code').fill(fresh!.code);
    await page.locator('form[action="/account/phone/confirm"] button').click();
    await expect(page.locator('#identity-error[data-error=invalid-code]')).toBeVisible();
    expect((await page.content()).includes('data-change="completed"'), 'refusal completed nothing').toBe(false);

    // The same form with both received codes completes the ordinary rebind.
    await page.locator('#identity-phone-old-code').fill(old!.code);
    await page.locator('#identity-phone-new-code').fill(fresh!.code);
    await page.locator('form[action="/account/phone/confirm"] button').click();
    await expect(page.locator('#identity-phone-done[data-change=completed]')).toBeVisible();

    // The session stays the same signed-in person; settings still render.
    await page.goto(`${identityApp.origin}/account/settings`);
    await expect(page.locator(`${settings} h1`)).toBeVisible();
  } finally {
    await context.close();
  }
});

test('identity_settings_support_direction_offers_no_self_override', async ({ browser, identityApp }) => {
  const context = await browser.newContext({ javaScriptEnabled: false });
  try {
    const page = await context.newPage();
    await signIn(page, identityApp);
    await page.goto(`${identityApp.origin}/account/phone/support`);
    await expect(page.locator('#identity-support-direction[data-support-direction]')).toBeVisible();
    // Direction only: no actor field, no approval control, no self-review form.
    await expect(page.locator('input[name=actor]')).toHaveCount(0);
    await expect(page.locator('input[name=approval]')).toHaveCount(0);
    await expect(page.locator('form[action="/console/support/phone-change/review"]')).toHaveCount(0);

    // The staff channel refuses the end-user cookie outright: with only the user session
    // the guard answers 401 with no-store and never renders the approval surface.
    const probe = await page.goto(`${identityApp.origin}/console/support/phone-change/review`);
    expect(probe!.status(), 'user cookie confers no staff authority').toBe(401);
    expect(probe!.headers()['cache-control'], 'refusal is uncacheable').toBe('no-store');
    expect((await probe!.text()).includes('support-approval'), 'no approval surface leaked').toBe(false);
  } finally {
    await context.close();
  }
});
