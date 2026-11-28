import {createHmac} from 'node:crypto';
import {test,expect} from './fixtures';
import {withTarget} from './maintenance-target';

// The target's authenticator app reads the single authenticated presentation.
function totp(uri:string) {
  const secret=new URL(uri).searchParams.get('secret')!;
  if(!/^[A-Z2-7]+$/.test(secret)) throw Error('invalid TOTP presentation');
  const bits=Array.from(secret,ch=>'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'.indexOf(ch).toString(2).padStart(5,'0')).join('');
  const key=Buffer.from(bits.match(/.{8}/g)!.map(b=>parseInt(b,2)));
  const counter=Buffer.alloc(8); counter.writeBigUInt64BE(BigInt(Math.floor(Date.now()/30000)));
  const hash=createHmac('sha1',key).update(counter).digest();
  return String((hash.readUInt32BE(hash[19]&15)&0x7fffffff)%1000000).padStart(6,'0');
}

test('deactivated target enrolls one fresh factor through its committed restore grant',async({page,virtualAuthenticator})=>{
  void virtualAuthenticator;
  const factor=process.env.E2E_FACTOR;
  if(factor!=='passkey' && factor!=='totp')throw Error('expected isolated maintenance runner');
  await withTarget(async target=>{
    await page.context().route(/^https?:\/\//, route=>new URL(route.request().url()).origin===target.origin?route.continue():route.abort());
    expect((await page.goto(target.origin+'/console/sign-in'))?.status()).toBe(404);
    await page.goto(target.origin+'/');
    expect(await page.evaluate(()=>isSecureContext)).toBe(true);
    await page.getByRole('button',{name:'Send target code'}).click();
    await page.getByLabel('Target code').fill(await target.recipientCode());
    await page.getByRole('button',{name:'Verify target code'}).click();
    await page.getByRole('button',{name:'Begin '+factor}).click();
    if(factor==='totp')await page.getByLabel('Authenticator code').fill(totp(await page.locator('#provisioning').innerText()));
    await page.getByRole('button',{name:'Confirm '+factor}).click();
    await expect(page.getByRole('status')).toHaveText('Factor enrolled');
    await target.checkCommitted(factor);
    expect((await page.goto(target.origin+'/console/audit'))?.status()).toBe(404);
    expect((await page.context().cookies()).map(c=>c.name)).toEqual(['__Host-target']);
  });
});
