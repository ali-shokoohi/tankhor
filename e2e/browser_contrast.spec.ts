import {expect,test} from './fixtures';

test('rendered_console_text_and_focus_meet_unrounded_contrast',async({page,consoleApp})=>{
  await page.goto(consoleApp.origin+'/console/sign-in?lang=en');
  await page.locator('#sign-in-phone').fill('+989120000001');
  await page.locator('form[action$="/request-code"] button').click();
  await page.locator('#otp-phone').fill('+989120000001');
  await page.locator('#otp-code').fill(await consoleApp.nextCode());
  await page.locator('form[action$="/verify-code"] button').click();
  const factor=page.locator('form[action="/console/sign-in/totp"]');
  await factor.locator('[name=code]').fill('654322'); await factor.locator('button').click();
  for(const theme of ['light','dark']) for(const path of ['/console','/console/settings','/console/sign-in']) {
    const r=await page.goto(`${consoleApp.origin}${path}?theme=${theme}&lang=en`);
    expect(r?.status()).toBe(200); await expect(page.locator('html')).toHaveAttribute('data-theme',theme);
    const selectors=path==='/console' ? ['h1','.tk-status-copy','.tk-label','.tk-nav-link','select','button'] : path==='/console/settings' ? ['h1','.tk-setting-row a','.tk-setting-key','.tk-setting-bounds'] : ['h1','main p','form label','#sign-in-phone','form button'];
    for(const selector of selectors) {
      const el=page.locator(selector).first(); await expect(el).toBeVisible();
      const control=await el.evaluate(n=>n.matches('input,select,button'));
      if(control){for(let i=0;i<24 && !await el.evaluate(n=>n.matches(':focus-visible'));++i) await page.keyboard.press('Tab');await expect(el).toBeFocused();}
      const samples=await el.evaluate(n=>{
        type RGB=number[];
        function parse(s:string):RGB {const v=s.match(/[\d.]+/g); if(!/^rgba?\(/.test(s)||!v)throw Error('unsupported rendered color: '+s);return v.map(Number);}
        function blend(a:RGB,b:RGB){const alpha=a[3]??1;return a.slice(0,3).map((x,i)=>alpha*x+(1-alpha)*b[i]);}
        function lum(c:RGB){return c.slice(0,3).map(x=>x/255).map(x=>x<=0.04045?x/12.92:((x+0.055)/1.055)**2.4).reduce((v,x,i)=>v+x*[0.2126,0.7152,0.0722][i],0);}
        function ratio(a:RGB,b:RGB){const x=lum(a),y=lum(b);return (Math.max(x,y)+0.05)/(Math.min(x,y)+0.05);}
        let outside:RGB=[255,255,255];const layers:Element[]=[];
        for(let p=n.parentElement;p;p=p.parentElement)layers.unshift(p);
        for(const p of [...layers,n]){const s=getComputedStyle(p);if(s.opacity!=='1'||s.backgroundImage!=='none')throw Error('non-flat sample requires painted pixel measurement');}
        for(const p of layers)outside=blend(parse(getComputedStyle(p).backgroundColor),outside);
        const s=getComputedStyle(n),bg=blend(parse(s.backgroundColor),outside),px=parseFloat(s.fontSize);
        const large=px>=24 || (px>=56/3 && Number(s.fontWeight)>=700);
        const samples=[{role:'text',ratio:ratio(blend(parse(s.color),bg),bg),min:large?3:4.5}];
        if(n.matches('input,select,button')){
          samples.push({role:'boundary',ratio:Math.max(ratio(bg,outside),parseFloat(s.borderTopWidth)>0?ratio(blend(parse(s.borderTopColor),bg),outside):1),min:3});
          samples.push({role:'focus',ratio:parseFloat(s.outlineWidth)>0&&s.outlineStyle!=='none'?ratio(blend(parse(s.outlineColor),outside),outside):1,min:3});
        }return samples;
      });
      for(const sample of samples)expect.soft(sample.ratio,`${theme} ${path} ${selector} ${sample.role}`).toBeGreaterThanOrEqual(sample.min);
    }
  }
});
