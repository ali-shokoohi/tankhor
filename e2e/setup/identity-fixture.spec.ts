import { expect, test } from '@playwright/test';
import { withIdentity } from '../backend';

test('identity_fixture_isolated_receivers_and_teardown', async ({ browser }, info) => {
  const project = info.project.name;
  let stoppedOrigin: URL | undefined;
  for (const outcomes of [
    { primary: 'accepted', secondary: 'accepted' },
    { primary: 'unavailable', secondary: 'accepted' },
  ] as const) {
    await withIdentity(project, outcomes, async (app) => {
      const origin = new URL(app.origin);
      expect(origin.origin !== stoppedOrigin?.origin, 'fresh executable origin').toBe(true);
      const context = await browser.newContext({ javaScriptEnabled: false });
      try {
        const page = await context.newPage();
        await page.goto(`${app.origin}/account`);
        await expect(page.locator('input[name=phone]')).toBeVisible();
        await page.locator('input[name=phone]').fill('09120000017');
        await page.locator('form[action="/sign-in/send"] button').click();
        await expect(page.locator('input[name=code]')).toBeVisible();
        const primary = app.takeSubmission('primary');
        const secondary = app.takeSubmission('secondary');
        expect(Boolean(primary), 'one primary submission').toBe(true);
        expect(Boolean(secondary) === (outcomes.primary === 'unavailable')).toBe(true);
        expect(primary?.transport).toBe(project === 'real' ? 'form' : 'fake');
        if (secondary) {
          expect(secondary.transport).toBe(project === 'real' ? 'json' : 'fake');
          expect(secondary.code === primary?.code, 'same challenge digits').toBe(true);
        }
        expect(!app.takeSubmission('primary') && !app.takeSubmission('secondary')).toBe(true);
      } finally {
        await context.close();
      }
      stoppedOrigin = origin;
    });
  }
  // A fresh context has no prior cookies, cache or connection to the disposed app.
  const context = await browser.newContext();
  try {
    const page = await context.newPage();
    await expect(page.goto(`${stoppedOrigin!.origin}/account`, { timeout: 1500 })).rejects.toThrow();
  } finally {
    await context.close();
  }
});
