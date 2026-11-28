import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { once } from 'node:events';
import { test, expect } from '../fixtures';

const root = resolve(__dirname, '../..');
const origin = 'http://localhost:17319';
const pages = new Map<string,string>();
test.beforeAll(() => {
  const dir = mkdtempSync(join(tmpdir(), 'tankhor-bridge-'));
  const env = {...process.env, TANKHOR_BRIDGE_TEST_PAGES: dir};
  try {
    execFileSync('cargo', ['test','-q','-p','web','--features','admin/mocks','--test','passkey_browser_pages'], {cwd:root,env});
    execFileSync('cargo', ['build','-q','-p','infra-auth','--example','browser_contract'], {cwd:root,env});
    for (const name of ['registration','authentication']) pages.set(name,readFileSync(join(dir,name),'utf8'));
  } finally { rmSync(dir,{recursive:true,force:true}); }
});

for (const ceremony of ['registration','authentication']) {
  test(`${ceremony} submits the browser credential from the rendered page`, async ({page, virtualAuthenticator}) => {
    void virtualAuthenticator;
    const verifier = spawn(join(root,'target/debug/examples/browser_contract'),[origin],{stdio:['pipe','pipe','ignore']});
    const closed = once(verifier,'close');
    const lines = createInterface({input:verifier.stdout})[Symbol.asyncIterator]();
    const next = async () => { const line = await lines.next(); if(line.done) throw Error('verifier closed'); return JSON.parse(line.value); };
    const violations:string[] = [];
    const external:string[] = [];
    let html = '';
    let submitted: URLSearchParams | undefined;
    try {
      await page.exposeFunction('reportCsp', () => violations.push('violation'));
      await page.addInitScript(() => document.addEventListener('securitypolicyviolation', () => (window as any).reportCsp()));
      await page.route('**/*', async route => {
        const req=route.request(), url=new URL(req.url());
        if(url.origin!==origin){ external.push(url.origin); return route.abort(); }
        if(url.pathname==='/console/static/passkey.js') return route.fulfill({contentType:'application/javascript',path:join(root,'crates/web/static/passkey.js')});
        if(url.pathname.endsWith('.css')) return route.fulfill({contentType:'text/css',body:''});
        if(req.method()==='POST') { submitted=new URLSearchParams(req.postData()!); return route.fulfill({status:204}); }
        return route.fulfill({contentType:'text/html',body:html,headers:{'Content-Security-Policy':"default-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'; connect-src 'self'; font-src 'self'; img-src 'self' data:; script-src 'self'; style-src 'self'"}});
      });
      let options=await next();
      // Independent assertion driver: enroll this test's authenticator with the verifier first.
      if(ceremony==='authentication') {
        await page.goto(origin);
        const enrollment=await page.evaluate(async json => {
          const publicKey=PublicKeyCredential.parseCreationOptionsFromJSON(json.publicKey);
          const result=await navigator.credentials.create({publicKey}) as PublicKeyCredential;
          return result.toJSON();
        },options);
        verifier.stdin.write(JSON.stringify(enrollment)+'\n');
        options=await next();
      }
      // Use the actual rendered begin page. Substitute only its public adapter output,
      // using the options issued by the verifier that will check this submission.
      const escaped=JSON.stringify(options).replaceAll('&','&amp;').replaceAll('<','&lt;');
      html=pages.get(ceremony)!.replace(/(<output id="passkey-options"[^>]*>)[^<]*(<\/output>)/,(_,a,b)=>a+escaped+b);
      const path='/console/'+(ceremony==='registration'?'enrol':'sign-in')+'/passkey';
      await page.goto(origin+path+'/begin');
      const rendered=JSON.parse(await page.locator('#passkey-options').innerText());
      const pk=rendered.publicKey;
      expect(typeof pk.challenge).toBe('string');
      expect(ceremony==='registration'?typeof pk.user.id:typeof pk.allowCredentials[0].id).toBe('string');
      const csrf=await page.locator('[name=csrf_token]').inputValue();
      expect(csrf.length).toBeGreaterThan(0);
      expect(await page.evaluate(()=>[PublicKeyCredential.parseCreationOptionsFromJSON,PublicKeyCredential.parseRequestOptionsFromJSON,PublicKeyCredential.prototype.toJSON].every(x=>typeof x==='function'))).toBe(true);
      await page.locator(`form[action="${path}/finish"] button`).click();
      await expect.poll(async()=> submitted?'submitted':(await page.locator('#passkey-status').textContent())||'pending',{timeout:3500}).toBe('submitted');
      expect(submitted!.get('csrf_token')===csrf).toBe(true);
      const data=JSON.parse(submitted!.get('response')!);
      const client=JSON.parse(Buffer.from(data.response.clientDataJSON,'base64url').toString());
      expect(client.type).toBe(ceremony==='registration'?'webauthn.create':'webauthn.get');
      expect(client.origin).toBe(origin);
      expect(client.challenge===pk.challenge).toBe(true);
      expect(Boolean(data.response.attestationObject)).toBe(ceremony==='registration');
      expect(Boolean(data.response.signature)).toBe(ceremony==='authentication');
      verifier.stdin.write(JSON.stringify(data)+'\n');
      const verified=await next();
      expect(ceremony==='registration'?Boolean(verified.publicKey.allowCredentials.length):verified===true).toBe(true);
      expect(external).toEqual([]); expect(violations).toEqual([]);
    } finally { verifier.kill(); await closed; }
  });
}

for (const scenario of ['malformed', 'missing challenge', 'cancelled', 'unsupported']) {
  test(`sign-in handles ${scenario} without submitting credentials`, async ({page}) => {
    const options = scenario === 'malformed' ? '{' : JSON.stringify({ publicKey:
      scenario === 'missing challenge' ? {} : { challenge: 'Y2hhbGxlbmdl', rpId: 'localhost' } });
    const html = pages.get('authentication')!.replace(/(<output id="passkey-options"[^>]*>)[^<]*(<\/output>)/, (_,a,b) => a+options+b);
    let posted = false;
    await page.route('**/*', async route => {
      const req = route.request(), url = new URL(req.url());
      if (url.origin !== origin) return route.abort();
      if (req.method() === 'POST') { posted = true; return route.abort(); }
      if (url.pathname.endsWith('passkey.js')) return route.fulfill({contentType:'application/javascript',path:join(root,'crates/web/static/passkey.js')});
      if (url.pathname.endsWith('.css')) return route.fulfill({contentType:'text/css',body:''});
      return route.fulfill({contentType:'text/html',body:html});
    });
    await page.goto(origin+'/console/sign-in/passkey/begin');
    await page.evaluate(scenario => {
      if (scenario === 'unsupported') Object.defineProperty(window,'PublicKeyCredential',{value:undefined});
      Object.defineProperty(navigator.credentials,'get',{value:async()=>{
        document.body.dataset.called='yes';
        throw new DOMException('private diagnostic canary','NotAllowedError');
      }});
    },scenario);
    await page.locator('form button').click();
    const status=page.locator('#passkey-status');
    await expect(status).toHaveText((await status.getAttribute('data-failure'))!);
    expect(await page.locator('body').getAttribute('data-called')).toBe(scenario==='cancelled'?'yes':null);
    await expect(page.locator('[name=response]')).toHaveValue('');
    expect(posted).toBe(false);
  });
}
