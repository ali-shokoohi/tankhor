import {expect, test} from './fixtures';
import type {Page} from '@playwright/test';
import type {ConsoleFixture} from './backend';

import {openReviewedChange} from './reviewed-change';

test('browser_dialog_returns_focus_without_traps', async ({page, consoleApp}) => {
  await openReviewedChange(page, consoleApp);
  await page.locator('#publish-form [name=urgent]').check();
  let posts = 0;
  page.on('request', req => { if (req.method()==='POST' && new URL(req.url()).pathname.endsWith('/publish')) posts++; });
  const dialog = page.locator('dialog[data-return-focus]');
  await expect(dialog, 'publish-ready document must contain the delivered confirmation dialog').toHaveCount(1);
  const id = await dialog.getAttribute('data-return-focus');
  const opener = await page.evaluateHandle(id => document.getElementById(id!), id);
  expect(await opener.evaluate(el => !!el?.isConnected)).toBe(true);
  const onOpener = () => opener.evaluate(el => el === document.activeElement);
  const budget = await page.locator('a[href],input,button,select,textarea,[tabindex]').count()+2;
  for (let i=0; i<budget && !await onOpener(); ++i) await page.keyboard.press('Tab');
  expect(await onOpener(), 'Tab should reach the real opener').toBe(true);
  await page.keyboard.press('Tab');
  const next = await page.evaluateHandle(() => document.activeElement);
  expect(await next.evaluate(el => !!el && el !== document.body)).toBe(true);
  await page.keyboard.press('Shift+Tab');
  expect(await onOpener()).toBe(true);

  for (const dismissal of ['close','Escape']) {
    await page.keyboard.press('Enter');
    await expect(dialog).toBeVisible();
    expect(await dialog.evaluate(el => el.matches(':modal') && el.contains(document.activeElement))).toBe(true);
    const controls = dialog.locator('button:visible:enabled, input:visible:enabled, select:visible:enabled, textarea:visible:enabled, a[href]:visible');
    const count = await controls.count();
    expect(count).toBeGreaterThan(0);
    for (const key of ['Tab','Shift+Tab']) {
      const reached = new Set<number>();
      for (let i=0; i<count+2; ++i) {
        await page.keyboard.press(key);
        const index = await controls.evaluateAll(els => els.indexOf(document.activeElement!));
        if (index >= 0) reached.add(index);
      }
      expect(reached.size, `${key} reaches each modal control`).toBe(count);
    }
    if (dismissal === 'close') {
      const close = dialog.locator('form[method=dialog] button[value=cancel]');
      for (let i=0; i<count+2 && !await close.evaluate(el=>el===document.activeElement); ++i) await page.keyboard.press('Tab');
      await expect(close).toBeFocused(); await page.keyboard.press('Enter');
    } else await page.keyboard.press('Escape');
    await expect(dialog).not.toBeVisible();
    expect(posts).toBe(0);
    expect(await onOpener(), `${dismissal} returns to the same opener node`).toBe(true);
    await page.keyboard.press('Tab');
    expect(await next.evaluate(el=>el===document.activeElement), 'Tab resumes page order').toBe(true);
    await page.keyboard.press('Shift+Tab'); expect(await onOpener()).toBe(true);
  }
  await page.keyboard.press('Enter');
  await expect(dialog).toBeVisible();
  await dialog.locator('[data-confirm-publication]').click();
  await expect(page.locator('.publication-status')).toHaveAttribute('data-publication-state','completed');
  expect(posts).toBe(1);
});

async function checkUnenhancedPublish(page: Page, consoleApp: ConsoleFixture) {
  await openReviewedChange(page, consoleApp);
  const form = page.locator('#publish-form');
  const urgent = form.locator('[name=urgent]');
  let posts = 0;
  page.on('request', r => { if (r.method() === 'POST' && new URL(r.url()).pathname.endsWith('/publish')) posts++; });
  await form.locator('button[type=submit]').click();
  await expect(urgent).not.toBeChecked();
  await expect(form.locator(':invalid')).toHaveCount(1);
  expect(posts).toBe(0);
  await urgent.check();
  await form.locator('button[type=submit]').click();
  await expect(page.locator('.publication-status')).toHaveAttribute('data-publication-state', 'completed');
  expect(posts).toBe(1);
}

test.describe('unenhanced publish', () => {
  test.use({javaScriptEnabled: false});
  test('publication_fallback_without_javascript', async ({page, consoleApp}) => {
    await checkUnenhancedPublish(page, consoleApp);
  });
});

test('publication_fallback_without_dialog_asset', async ({page, consoleApp}) => {
  let unavailable = 0;
  await page.route('**/console/static/dialog.js', route => { unavailable++; return route.abort(); });
  await checkUnenhancedPublish(page, consoleApp);
  expect(unavailable).toBeGreaterThan(0);
});
