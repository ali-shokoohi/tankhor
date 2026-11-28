import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {createHmac} from 'node:crypto';
import type {Page} from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import {test,expect} from './fixtures';
import type {ConsoleFixture} from './backend';

// Simulate the real recipient's authenticator using its one-time enrollment display.
function totp(uri:string, offset:number) {
  const key=new URL(uri).searchParams.get('secret');
  if (!key || !/^[A-Z2-7]+=*$/.test(key)) throw Error('invalid provisioning display');
  const bits=[...key.replace(/=+$/,'')].map(x=>'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'.indexOf(x).toString(2).padStart(5,'0')).join('');
  const count=Buffer.alloc(8); count.writeBigUInt64BE(BigInt(Math.floor(Date.now()/30000)+offset));
  const mac=createHmac('sha1',Buffer.from((bits.match(/.{8}/g)||[]).map(x=>parseInt(x,2)))).update(count).digest();
  return ((mac.readUInt32BE(mac[mac.length-1]&15)&0x7fffffff)%1000000).toString().padStart(6,'0');
}
async function authenticate(p:Page,app:ConsoleFixture,real:boolean) {
  async function otp(enroll:boolean){
    await p.goto(app.origin+'/console/sign-in?lang=en'+(enroll?'&purpose=addition':''));
    await p.locator('#sign-in-phone').fill('+989120000001'); await p.locator('form[action$="/request-code"] button').click();
    await p.locator('#otp-phone').fill('+989120000001'); await p.locator('#otp-code').fill(await app.nextCode());
    await p.locator('form[action$="/verify-code"] button').click();
  }
  let uri='';
  if(real){
    await otp(true); await p.locator('form[action$="/enrol/totp/begin"] button').click();
    uri=await p.locator('#provisioning').innerText();
    await p.locator('form[action$="/enrol/totp/finish"] [name=code]').fill(totp(uri,-1));
    await p.locator('form[action$="/enrol/totp/finish"] button').click();
    await expect(p).toHaveURL(/\/console\/admins$/); await p.context().clearCookies();
  }
  await otp(false);
  const f=p.locator('form[action="/console/sign-in/totp"]');
  await f.locator('[name=code]').fill(real?totp(uri,0):'654322'); await f.locator('button').click();
  const r=await p.goto(app.origin+'/console/audit?lang=en');expect(r?.status()).toBe(200);
  await expect(p.locator('main h1')).toHaveText('Audit log');
}

test('authenticated_editor_preference_handoff',async({page,consoleApp},info)=>{
  await authenticate(page,consoleApp,info.project.name==='real');
  const path='/console/settings/upload_max_mb';
  await page.goto(consoleApp.origin+path+'?lang=en&theme=light');
  const field=page.locator('#setting-value-input');
  const version=await page.locator('.tk-setting-metadata code').innerText();
  let draftPosts=0;page.on('request',r=>{if(r.method()==='POST'&&new URL(r.url()).pathname.endsWith('/drafts'))draftPosts++;});
  await field.fill('16');
  if(!await page.locator('#console-locale-select').count())await page.locator('.tk-nav-link').click();
  await page.locator('#console-locale-select').selectOption('fa');
  await page.locator('#console-theme-select').selectOption('dark');
  const receipt=page.waitForResponse(r=>r.request().method()==='POST'&&new URL(r.url()).pathname==='/console/preferences');
  await page.locator('form[action="/console/preferences"] button,button[formaction="/console/preferences"]').click();
  const response=await receipt,req=response.request(),h=await req.allHeaders();
  console.log('preference handoff', {sameOrigin:h.origin===consoleApp.origin,urlencoded:h['content-type']?.startsWith('application/x-www-form-urlencoded'),csrfPresent:!!new URLSearchParams(req.postData()||'').get('csrf_token'),status:response.status()});
  expect(response.status()).toBe(303);await expect(page).toHaveURL(u=>u.pathname===path);
  await expect(field).toHaveValue('16');await expect(page.locator('html')).toHaveAttribute('lang','fa');await expect(page.locator('html')).toHaveAttribute('data-theme','dark');
  await expect(page.locator('.tk-setting-metadata code')).toHaveText(version);
  await page.goto(consoleApp.origin+path+'?lang=en');await expect(field).toHaveValue('15');expect(draftPosts).toBe(0);
});

test('console_locale_theme_keyboard_and_axe_matrix',async({page,consoleApp},info)=>{
  test.setTimeout(180000); await authenticate(page,consoleApp,info.project.name==='real');
  await page.emulateMedia({reducedMotion:'reduce'});
  const path='/console/settings/upload_max_mb', problems:string[]=[];
  for(const lang of ['fa','en']) for(const theme of ['light','dark','system']) for(const width of [360,768,1024,1440]) {
    const cell=`${lang}/${theme}/${width}`;
    const check=(ok:boolean,desc:string)=>{if(!ok)problems.push(`${cell}: ${desc}`);};
    await page.setViewportSize({width,height:900});
    await page.goto(consoleApp.origin+path+`?lang=${lang}&theme=${theme}`);
    const html=page.locator('html'), field=page.locator('#setting-value-input');
    check(await html.getAttribute('lang')===lang && await html.getAttribute('dir')===(lang==='fa'?'rtl':'ltr'),'language/direction');
    check(await html.getAttribute('data-theme')===theme,'theme');
    if(theme==='system'){
      await page.emulateMedia({colorScheme:'dark'});const dark=await html.evaluate(n=>getComputedStyle(n).backgroundColor);
      await page.emulateMedia({colorScheme:'light'});check(dark!==await html.evaluate(n=>getComputedStyle(n).backgroundColor),'system theme follows device');
    }
    check(await page.getByRole('main').count()===1 && await page.getByRole('heading',{level:1}).count()===1,'main and heading');
    check(await field.evaluate(n=>(n as HTMLInputElement).labels?.length===1),'named value control');
    const meta=page.locator('.tk-setting-metadata');
    check(await meta.locator('dd').first().innerText()===(lang==='fa'?'۱۵':'15'),'prose digits');
    check(await meta.locator('code[dir=ltr]').innerText().then(s=>/^[0-9a-f-]{36}$/.test(s)),'isolated version');
    await page.keyboard.press('Tab');check(await page.locator('.tk-skip-link').evaluate(n=>document.activeElement===n),'first Tab reaches skip link');
    await page.keyboard.press('Enter');check(await page.locator('main').evaluate(n=>document.activeElement===n),'skip to main');
    check(await field.evaluate(n=>matchMedia('(prefers-reduced-motion:reduce)').matches && getComputedStyle(n).transitionDuration==='0s'),'reduced motion');
    const audit=await new AxeBuilder({page}).analyze();
    for(const v of audit.violations)if(v.impact==='critical'||v.tags.some(t=>/^wcag2(?:1|2)?a{1,2}$/.test(t)))problems.push(`${cell}: axe ${v.id} (${v.nodes.length})`);
    await field.fill('16');
    // Use the delivered preference UI with an unsaved edit. A back-navigation
    // cache restore would not prove the preference handoff returned to this form.
    if(!await page.locator('#console-locale-select').count())await page.locator('.tk-nav-link').first().click();
    await page.locator('#console-locale-select').selectOption(lang==='fa'?'en':'fa');
    await page.locator('#console-theme-select').selectOption(theme==='dark'?'light':'dark');
    const receipt=page.waitForResponse(r=>r.request().method()==='POST'&&new URL(r.url()).pathname==='/console/preferences');
    await page.locator('form[action="/console/preferences"] button,button[formaction="/console/preferences"]').click();
    const status=(await receipt).status();
    check(status===303,`preference POST: expected 303, received ${status}`);
    check(new URL(page.url()).pathname===path && await field.count()===1 && await field.inputValue()==='16','preference switch retains unsaved value and editor');
    console.log('matrix cell exercised:',info.project.name,cell);
  }
  expect(problems).toEqual([]);
});

test.describe('full-page fallback',()=>{
  test.use({javaScriptEnabled:false});
  test('no_js_totp_and_no_htmx_management',async({page,consoleApp},info)=>{
    await authenticate(page,consoleApp,info.project.name==='real');
    await page.goto(consoleApp.origin+'/console/settings/upload_max_mb?lang=en');
    await page.locator('#setting-value-input').fill('16');await page.locator('form[action$="/drafts"] button').click();
    await expect(page).toHaveURL(/\/console\/changes\//);
    await page.locator('form[action$="/preview"] button').click();
    await expect(page.locator('.change-impact-details')).toContainText('preserve-stored/validate-new-only');
  });
});

test('swagger_initializes_under_strict_csp_without_external_requests',async({page,consoleApp},info)=>{
  await authenticate(page,consoleApp,info.project.name==='real');
  const origin=consoleApp.origin,external:string[]=[],violations:string[]=[];
  await page.exposeFunction('recordViolation',(directive:string)=>violations.push(directive));
  await page.addInitScript(()=>document.addEventListener('securitypolicyviolation',e=>(window as any).recordViolation(e.effectiveDirective)));
  const cdp=await page.context().newCDPSession(page);await cdp.send('Network.enable');
  cdp.on('Network.requestWillBeSent',e=>{const url=new URL(e.request.url);if(/^https?:$/.test(url.protocol)&&url.origin!==origin)external.push(url.origin);});
  await page.context().route(/^https?:\/\//,route=>{if(new URL(route.request().url()).origin===origin)return route.continue();external.push(new URL(route.request().url()).origin);return route.abort();});
  const schema=page.waitForResponse(r=>r.url()===origin+'/api/v1/openapi.json'&&r.ok());
  const doc=await page.goto(origin+'/api/docs');expect(doc?.status()).toBe(200);
  expect(new URL(page.url()).origin).toBe(origin);expect(doc?.headers()['content-security-policy']).toMatch(/script-src 'self'(?:;|$)/);
  await expect.soft(page.locator('.opblock-get').filter({hasText:'/api/v1/health'})).toBeVisible();
  expect(await (await schema).json()).toEqual(JSON.parse(readFileSync(resolve(__dirname,'../docs/openapi.json'),'utf8')));
  expect.soft(violations).toEqual([]);expect(external).toEqual([]);await cdp.detach();
});
