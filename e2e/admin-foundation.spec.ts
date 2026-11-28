import {createHmac} from 'node:crypto';
import type {Page} from '@playwright/test';
import {expect, test} from './fixtures';

test.use({fakeEligibility: 'pending-passkey'});

// A simulated authenticator reads only the one-time provisioning display.
function authenticatorCode(uri: string): string {
  const key = new URL(uri).searchParams.get('secret');
  if (!key || !/^[A-Z2-7]+=*$/.test(key)) throw Error('invalid provisioning data');
  const bits = [...key.replace(/=+$/, '')].map(c =>
    'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'.indexOf(c).toString(2).padStart(5, '0')).join('');
  const secret = Buffer.from((bits.match(/.{8}/g) || []).map(x => parseInt(x, 2)));
  const counter = Buffer.alloc(8);
  counter.writeBigUInt64BE(BigInt(Math.floor(Date.now()/30000)));
  const mac = createHmac('sha1', secret).update(counter).digest();
  return ((mac.readUInt32BE(mac[mac.length-1] & 15) & 0x7fffffff) % 1000000).toString().padStart(6,'0');
}

test('J5_foundation_safe_change_and_recovery', async ({page, browser, consoleApp, virtualAuthenticator}, info) => {
  void virtualAuthenticator;
  test.setTimeout(120000);
  const origin = consoleApp.origin;
  const upload = 'upload_max_mb';
  const setting = (key: string) => `/console/settings/${key}`;
  const live = (p: Page) => p.locator('.tk-setting-metadata dd').first();
  const submit = (p: Page, suffix: string) => p.locator(`form[action$="${suffix}"] button[type=submit]`).click();
  async function visit(p: Page, path: string) {
    const u = new URL(path, origin); u.searchParams.set('lang','en');
    const r = await p.goto(u.href);
    expect(r?.status()).toBe(200);
    expect(new URL(p.url()).pathname).toBe(u.pathname);
  }
  async function otp(p: Page, phone: string, enrollment: boolean) {
    await visit(p, '/console/sign-in'+(enrollment?'?purpose=addition':''));
    await p.locator('#sign-in-phone').fill(phone); await submit(p,'/request-code');
    await p.locator('#otp-phone').fill(phone);
    await p.locator('#otp-code').fill(await consoleApp.nextCode());
    await submit(p,'/verify-code');
  }
  async function passkey(prefix: string) {
    await submit(page,prefix+'/begin');
    const finish=page.waitForResponse(r=>r.request().method()==='POST' && new URL(r.url()).pathname===prefix+'/finish');
    await submit(page,prefix+'/finish'); expect((await finish).status()).toBe(303);
  }
  async function draft(key: string, value: string) {
    await visit(page,setting(key));
    await page.locator('#setting-value-input').fill(value); await submit(page,'/drafts');
    await expect(page).toHaveURL(/\/console\/changes\/[\da-f-]+/);
    const path=new URL(page.url()).pathname;
    await visit(page,path); return path;
  }
  async function preview() {
    await submit(page,'/preview');
    await expect(page.locator('.change-impact-details')).toBeVisible();
  }
  async function approveAndPublish(path: string) {
    await submit(page,'/approve'); await visit(page,path);
    const form=page.locator('form[action$="/publish"]');
    await expect(form.locator('[name=approval_id]')).not.toHaveValue('');
    await form.locator('[name=urgent]').check(); await form.locator('button').click();
    await page.getByRole('dialog').locator('[data-confirm-publication]').click();
    const status=page.locator('.publication-status[data-publication-state="completed"]');
    await expect(status).toBeVisible(); return (await status.locator('code').first().innerText()).trim();
  }
  async function audit(actor: string, action: string, subject: string) {
    await visit(page,'/console/audit?'+new URLSearchParams({actor:'admin:'+actor,action,subject}));
    const cells=page.locator('tbody tr').first().locator('td');
    await expect(cells.nth(1)).toHaveText('admin:'+actor);
    await expect(cells.nth(2)).toHaveText(action); await expect(cells.nth(3)).toHaveText(subject);
  }

  await otp(page,'+989120000001',true); await passkey('/console/enrol/passkey');
  await page.context().clearCookies(); await otp(page,'+989120000001',false);
  await passkey('/console/sign-in/passkey');
  await visit(page,'/console/admins'); const admins=page.locator('main li code');
  await expect(admins).toHaveCount(1); const actor=await admins.innerText();

  await visit(page,setting(upload)); await expect(live(page)).toHaveText('15');
  const baseline=await page.locator('.tk-setting-metadata code').innerText();
  const change=await draft(upload,'16');
  await expect(page.locator('.change-meta strong')).toHaveText(['15','16']);
  await visit(page,setting(upload)); await expect(live(page)).toHaveText('15');
  await visit(page,change); await preview();
  await expect(page.locator('.change-impact-details')).toContainText('preserve-stored/validate-new-only');
  const published=await approveAndPublish(change);
  await visit(page,setting(upload)); await expect(live(page)).toHaveText('16');
  await expect(page.locator('.tk-history-value').filter({hasText:/^16$/})).toBeVisible();
  await audit(actor,'approved','change:'+change.split('/').pop());
  await audit(actor,'published','publication:'+published);

  await visit(page,`/console/versions/${baseline}?subject=setting:${upload}`);
  await submit(page,'/rollback'); await expect(page).toHaveURL(/\/console\/changes\//);
  const rollback=new URL(page.url()).pathname; expect(rollback).not.toBe(change);
  await visit(page,setting(upload)); await expect(live(page)).toHaveText('16');
  await visit(page,rollback); await expect(page.locator('.change-meta strong')).toHaveText(['16','15']);
  await preview(); const restored=await approveAndPublish(rollback);
  expect(restored).not.toBe(published);
  await visit(page,setting(upload)); await expect(live(page)).toHaveText('15');
  await expect(page.locator('.tk-setting-metadata code')).not.toHaveText(baseline);
  await audit(actor,'rollback_created','change:'+rollback.split('/').pop());
  await audit(actor,'published','publication:'+restored);

  await draft('buyer_temp_photo_days','13'); await preview();
  await expect(page.locator('.change-lifetime-counts dd')).toHaveText(['Unavailable (unknown)','Unavailable (unknown)']);
  await submit(page,'/approve'); await expect(page.locator('#publication-error')).toBeVisible();
  await visit(page,setting('buyer_temp_photo_days')); await expect(live(page)).toHaveText('14');
  await visit(page,'/console/flags'); const rows=page.locator('.tk-flag-row'); await expect(rows).toHaveCount(6);
  for(const key of ['partner_widget_api','percentage_rollout','per_user_usage_limits','ticketing','external_notifications','paid_share_billing']) {
    const row=page.locator(`[data-flag-key="${key}"]`); await expect(row).toHaveAttribute('data-flag-state','off');
    await expect(row.locator('[data-flag-readiness="not_delivered"]')).toBeVisible();
  }

  await visit(page,'/console/admins'); await page.locator('form[action$="/invite"] [name=phone]').fill('+989120000002');
  await submit(page,'/invite'); await expect(admins).toHaveCount(2);
  const victim=(await admins.allInnerTexts()).find(x=>x!==actor)!; expect(victim).toBeTruthy();
  const targetContext=await browser.newContext({locale:'en-US'});
  try {
    const target=await targetContext.newPage(); await otp(target,'+989120000002',true);
    await submit(target,'/enrol/totp/begin'); const display=target.locator('#provisioning');
    await expect(display).toBeVisible();
    const code=info.project.name==='fake'?'654322':authenticatorCode(await display.innerText());
    await target.locator('form[action$="/enrol/totp/finish"] [name=code]').fill(code); await submit(target,'/enrol/totp/finish');
    await visit(target,'/console/audit'); await expect(target.locator('main h1')).toHaveText('Audit log');
    const session=(await targetContext.cookies(origin)).find(c=>c.name.endsWith('admin_session'));
    expect(Boolean(session?.value)).toBe(true);
    await visit(page,'/console/admins');
    // Scope the delivered recovery control to this target. Do not synthesize a POST or CSRF token.
    const recovery=page.locator(`form[action="/console/admins/${victim}/recover"], form[action="/console/admins/recover"]:has(input[name=target][value="${victim}"])`);
    await expect(recovery).toHaveCount(1); await recovery.locator('button[type=submit]').click();
    await audit(actor,'recovered','admin:'+victim);
    const attempted=target.waitForRequest(r=>r.isNavigationRequest() && new URL(r.url()).pathname==='/console/audit');
    const denied=await target.goto(origin+'/console/audit?lang=en');
    const cookieHeader=await (await attempted).headerValue('cookie');
    expect(cookieHeader?.split(/;\s*/).includes(session!.name+'='+session!.value)).toBe(true);
    const signIn=new URL(target.url()).pathname==='/console/sign-in';
    expect(signIn || [401,403].includes(denied?.status()??0)).toBe(true);
    await expect(target.locator('tbody tr')).toHaveCount(0);
  } finally { await targetContext.close(); }
});
