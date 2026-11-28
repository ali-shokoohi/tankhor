import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

test('T473 local axe analyzes a harmless document offline', async ({ page, context, browser }) => {
  const requests: string[] = [];
  await context.route(/^https?:\/\//, async route => {
    requests.push(route.request().url());
    await route.abort();
  });
  await context.setOffline(true);
  await page.setContent('<!doctype html><html lang="en"><title>Local harness</title><main><h1>Local harness</h1></main></html>');
  const results = await new AxeBuilder({ page }).analyze();
  expect(browser.version()).toBe('159.0.8154.6');
  expect(results.testEngine).toMatchObject({ name: 'axe-core', version: '4.14.1' });
  expect(results.passes.map(rule => rule.id)).toContain('document-title');
  expect(results.violations).toEqual([]);
  expect(requests).toEqual([]);
});
