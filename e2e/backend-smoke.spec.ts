import {test,expect} from './fixtures';

test('isolated executable accepts a fresh browser authentication', async ({page,browser,virtualAuthenticator,consoleApp},info)=>{
  void virtualAuthenticator;
  expect(browser.version()).toBe('159.0.8154.6');
  const offOrigin:string[]=[];
  await page.context().route(/^https?:\/\//, route=>{
    if(new URL(route.request().url()).origin===consoleApp.origin)return route.continue();
    offOrigin.push(new URL(route.request().url()).origin);return route.abort();
  });
  const real=info.project.name==='real';
  async function primary(addition:boolean){
    await page.goto(consoleApp.origin+'/console/sign-in?lang=en'+(addition?'&purpose=addition':''));
    expect(await page.evaluate(()=>window.isSecureContext)).toBe(true);
    await page.locator('#sign-in-phone').fill('+989120000001');
    await page.locator('form[action$="/request-code"] button').click();
    await page.locator('#otp-phone').fill('+989120000001');
    await page.locator('#otp-code').fill(await consoleApp.nextCode());
    await page.locator('form[action$="/verify-code"] button').click();
  }
  await primary(real);
  async function passkey(prefix:string){
    await page.locator(`form[action="${prefix}/begin"] button`).click();
    const done=page.waitForResponse(r=>new URL(r.url()).pathname===prefix+'/finish'&&r.request().method()==='POST');
    await page.locator(`form[action="${prefix}/finish"] button`).click();
    expect((await done).status()).toBe(303);
  }
  if(real){
    await passkey('/console/enrol/passkey');
    // Start with an empty cookie jar, retaining only the authenticator on this page.
    await page.context().clearCookies();
    await primary(false);
    await passkey('/console/sign-in/passkey');
  } else {
    const form=page.locator('form[action="/console/sign-in/totp"]');
    await form.locator('[name=code]').fill('654322');await form.locator('button').click();
  }
  const response=await page.goto(consoleApp.origin+'/console/audit?lang=en');
  expect(response?.status()).toBe(200);expect(new URL(page.url()).pathname).toBe('/console/audit');
  await expect(page.locator('main')).toBeVisible();expect(offOrigin).toEqual([]);
});
