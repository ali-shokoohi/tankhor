import type {Page} from '@playwright/test';
import {test,expect} from './fixtures';
import {openReviewedChange} from './reviewed-change';

async function measure(page:Page, label:string, scope:string) {
  const errors = await page.locator(scope).evaluate(root=>{
    const width=document.documentElement.clientWidth, problems:string[]=[];
    if(document.documentElement.scrollWidth>width+1) problems.push(`document ${document.documentElement.scrollWidth} > ${width}`);
    for(const el of root.querySelectorAll<HTMLElement>('a,button,input:not([type=hidden]),select,textarea,td,th')) {
      const r=el.getBoundingClientRect(); if(!r.width||!r.height)continue;
      if(r.left < -1 || r.right > width+1 || (el.matches('td,th') && el.scrollWidth>el.clientWidth+1)) problems.push(`${el.tagName} ${el.id} outside or clipped`);
    } return problems.slice(0,5);
  });
  expect.soft(errors,label).toEqual([]);
}

test('console_reflows_without_clipping_at_supported_viewports',async({page,consoleApp})=>{
  await openReviewedChange(page,consoleApp);
  const reviewed=page.url();
  // WCAG 1.4.10: 1280px at 400% zoom has a layout viewport of 320 CSS px.
  for(const width of [360,768,1024,1440,320]) {
    await page.setViewportSize({width,height:width===320?256:840});
    for(const lang of ['en','fa']) await test.step(`${lang} ${width}px`,async()=>{
      const goto=async(path:string)=>{const u=new URL(path,consoleApp.origin);u.searchParams.set('lang',lang);
        expect((await page.goto(u.href))?.status()).toBe(200);await expect(page.locator('html')).toHaveAttribute('lang',lang);};
      await goto('/console/settings/upload_max_mb');await expect(page.locator('#setting-value-input')).toBeVisible();
      await measure(page,`${lang} ${width} setting`,'main');
      await goto('/console/audit');await expect(page.locator('tbody tr').first()).toBeVisible();
      await measure(page,`${lang} ${width} audit`,'main');
      await goto(reviewed);await page.locator('#publish-form [name=urgent]').check();await page.locator('#publish-change').click();
      const dialog=page.locator('dialog[open]');await expect(dialog).toBeVisible();
      await measure(page,`${lang} ${width} confirmation`,'dialog[open]');
      await dialog.locator('form[method=dialog] button').click();await expect(dialog).toHaveCount(0);
    });
  }
});
