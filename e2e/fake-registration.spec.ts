import {test,expect} from './fixtures';

test.use({fakeEligibility: 'pending-passkey'});

test('pending fake administrator registers a browser passkey and signs in afresh', async ({page, consoleApp, virtualAuthenticator}) => {
  void virtualAuthenticator;
  const prefix = '/console/enrol/passkey';
  await page.goto(consoleApp.origin+'/console/sign-in?purpose=addition&lang=en');
  expect(await page.evaluate(() => location.origin === 'https://console.example.test' && isSecureContext)).toBe(true);
  await page.locator('#sign-in-phone').fill('+989120000001');
  await page.locator('form[action$="/request-code"] button').click();
  await page.locator('#otp-phone').fill('+989120000001');
  await page.locator('#otp-code').fill(await consoleApp.nextCode());
  await page.locator('form[action$="/verify-code"] button').click();
  await expect(page).toHaveURL(/\/console\/access\/enrol\?/);
  await page.locator(`form[action="${prefix}/begin"] button`).click();
  await expect(page.locator('#passkey-options')).toBeAttached();
  const optionsAreJson = await page.locator('#passkey-options').evaluate(el => {
    try { return !!JSON.parse(el.textContent || '').publicKey; } catch { return false; }
  });
  let posts = 0, result = 0;
  page.on('request', r => {
    if (new URL(r.url()).pathname === prefix+'/finish' && r.method()==='POST') posts++;
  });
  page.on('response', r => {
    if (new URL(r.url()).pathname === prefix+'/finish' && r.request().method()==='POST') result=r.status();
  });
  await page.locator(`form[action="${prefix}/finish"] button`).click();
  await expect.poll(() => result || `publicKey JSON=${optionsAreJson}, finish requests=${posts}`).toBe(303);
  await expect(page).toHaveURL(/\/console\/admins$/);
  await page.context().clearCookies();
  await page.goto(consoleApp.origin+'/console/sign-in?lang=en');
  await page.locator('#sign-in-phone').fill('+989120000001');
  await page.locator('form[action$="/request-code"] button').click();
  await page.locator('#otp-phone').fill('+989120000001');
  await page.locator('#otp-code').fill(await consoleApp.nextCode());
  await page.locator('form[action$="/verify-code"] button').click();
  await expect(page).toHaveURL(/\/console\/sign-in\/second-factor\?/);
  const begin = page.waitForResponse(r=>new URL(r.url()).pathname==='/console/sign-in/passkey/begin');
  await page.locator('form[action="/console/sign-in/passkey/begin"] button').click();
  expect((await begin).status()).toBe(200);
  const finish = page.waitForResponse(r=>r.request().method()==='POST' && new URL(r.url()).pathname==='/console/sign-in/passkey/finish');
  await page.locator('form[action="/console/sign-in/passkey/finish"] button').click();
  expect((await finish).status()).toBe(303);
  const response = await page.goto(consoleApp.origin+'/console/audit?lang=en');
  expect(response?.status()).toBe(200);
  expect(new URL(page.url()).pathname).toBe('/console/audit');
  await expect(page.locator('main h1')).toContainText(/audit/i);
});
