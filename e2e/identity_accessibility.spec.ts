// T081: identity-surface accessibility through isolated Chromium — keyboard order,
// focus indicators, error announcements, local axe, unrounded WCAG AA contrast,
// strict CSP, no-CDN requests, no-JS forms and FA/EN Fluent key parity, across
// sign-in/errors, settings, consent (privacy review) and the recovery journey.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import type { Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { expect, identityTest as test, restoreTest } from './fixtures';
import type { IdentityFixture } from './backend';

const SIGNIN = '#identity-signin';
const SETTINGS = '#identity-settings';
const PRIVACY = '#identity-privacy';
const SUPPORT = '#identity-support';
const USER_COOKIE = '__Host-tankhor_user_session';

type Problems = string[];
function checker(problems: Problems, cell: string) {
  return (ok: boolean, desc: string) => {
    if (!ok) problems.push(`${cell}: ${desc}`);
  };
}

async function signIn(page: Page, app: IdentityFixture, phone: string) {
  await page.goto(`${app.origin}/sign-in`);
  await page.locator('#identity-phone').fill(phone);
  await page.locator('form[action="/sign-in/send"] button').click();
  const code = page.locator('#identity-code');
  await expect(code).toBeVisible();
  const submission = app.takeSubmission('primary');
  expect(Boolean(submission && /^\d{6}$/.test(submission.code)), 'captured sign-in OTP').toBe(true);
  await code.fill(submission!.code);
  await page.locator('form[action="/sign-in/verify"] button').click();
  await expect(page).toHaveURL(`${app.origin}/account`);
}

// Saved through the delivered form; the reload proves the stored pair renders
// from the server, not from the swap fragment.
async function savePreferences(page: Page, origin: string, locale: string, theme: string) {
  await page.goto(`${origin}/account/settings`);
  await page.selectOption('#identity-locale', locale);
  await page.selectOption('#identity-theme', theme);
  const receipt = page.waitForResponse(
    (r) => r.url() === `${origin}/account/settings` && r.request().method() === 'POST',
  );
  await page.locator('form[action="/account/settings"] button').click();
  expect((await receipt).status()).toBe(200);
  await page.reload();
  await expect(page.locator(`${SETTINGS} h1`)).toBeVisible();
}

async function axeProblems(page: Page): Promise<string[]> {
  const audit = await new AxeBuilder({ page }).analyze();
  const found: string[] = [];
  for (const v of audit.violations) {
    if (v.impact === 'critical' || v.tags.some((t) => /^wcag2(?:1|2)?a{1,2}$/.test(t))) {
      found.push(`axe ${v.id} (${v.nodes.length})`);
    }
  }
  return found;
}

// Same in-page flat-layer sampler as browser_contrast.spec.ts: raw ratios, no rounding.
// Playwright serializes the function body; keep the element argument explicit.
async function contrastOf(el: ReturnType<Page['locator']>) {
  return el.evaluate((n: Element) => {
    type RGB = number[];
    function parse(s: string): RGB {
      const v = s.match(/[\d.]+/g);
      if (!/^rgba?\(/.test(s) || !v) throw Error('unsupported rendered color: ' + s);
      return v.map(Number);
    }
    function blend(a: RGB, b: RGB) {
      const alpha = a[3] ?? 1;
      return a.slice(0, 3).map((x, i) => alpha * x + (1 - alpha) * b[i]);
    }
    function lum(c: RGB) {
      return c
        .slice(0, 3)
        .map((x) => x / 255)
        .map((x) => (x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4))
        .reduce((v, x, i) => v + x * [0.2126, 0.7152, 0.0722][i], 0);
    }
    function ratio(a: RGB, b: RGB) {
      const x = lum(a);
      const y = lum(b);
      return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
    }
    let outside: RGB = [255, 255, 255];
    const layers: Element[] = [];
    for (let p = n.parentElement; p; p = p.parentElement) layers.unshift(p);
    for (const p of [...layers, n]) {
      const s = getComputedStyle(p);
      if (s.opacity !== '1' || s.backgroundImage !== 'none') {
        throw Error('non-flat sample requires painted pixel measurement');
      }
    }
    for (const p of layers) outside = blend(parse(getComputedStyle(p).backgroundColor), outside);
    const s = getComputedStyle(n);
    const bg = blend(parse(s.backgroundColor), outside);
    const px = parseFloat(s.fontSize);
    const large = px >= 24 || (px >= 56 / 3 && Number(s.fontWeight) >= 700);
    const samples = [{ role: 'text', ratio: ratio(blend(parse(s.color), bg), bg), min: large ? 3 : 4.5 }];
    if (n.matches('input,select,button')) {
      samples.push({
        role: 'boundary',
        ratio: Math.max(
          ratio(bg, outside),
          parseFloat(s.borderTopWidth) > 0 ? ratio(blend(parse(s.borderTopColor), bg), outside) : 1,
        ),
        min: 3,
      });
      samples.push({
        role: 'focus',
        ratio:
          parseFloat(s.outlineWidth) > 0 && s.outlineStyle !== 'none'
            ? ratio(blend(parse(s.outlineColor), outside), outside)
            : 1,
        min: 3,
      });
    }
    return samples;
  });
}

const SURFACES = [
  { path: '/account/settings', heading: `${SETTINGS} h1` },
  { path: '/account/privacy', heading: `${PRIVACY} h1` },
  { path: '/account/phone/support', heading: `${SUPPORT} h1` },
];

test('identity_surfaces_pass_local_axe_across_locales_and_themes', async ({ page, identityApp }) => {
  test.setTimeout(300_000);
  const problems: Problems = [];

  // Anonymous sign-in renders in the product default (fa/rtl); its theme is the
  // unauthenticated light/system palette because preferences belong to the account.
  {
    const say = checker(problems, 'sign-in/fa/default');
    await page.goto(`${identityApp.origin}/sign-in`);
    const html = page.locator('html');
    say((await html.getAttribute('lang')) === 'fa', 'lang=fa');
    say((await html.getAttribute('dir')) === 'rtl', 'dir=rtl');
    for (const v of await axeProblems(page)) say(false, v);
    // Error state of the same surface.
    await page.locator('#identity-phone').fill('not-a-phone');
    await page.locator('form[action="/sign-in/send"] button').click();
    await expect(page.locator(`${SIGNIN} #identity-error[role=alert][data-error=invalid-number]`)).toBeVisible();
    for (const v of await axeProblems(page)) say(false, `error state ${v}`);
  }

  await signIn(page, identityApp, '09120000061');

  const palette: Record<string, string> = {};
  for (const locale of ['fa', 'en']) {
    for (const theme of ['light', 'dark', 'system']) {
      await savePreferences(page, identityApp.origin, locale, theme);
      const expectDir = locale === 'fa' ? 'rtl' : 'ltr';
      for (const surface of SURFACES) {
        const cell = `${surface.path}/${locale}/${theme}`;
        const say = checker(problems, cell);
        await page.goto(`${identityApp.origin}${surface.path}`);
        await expect(page.locator(surface.heading)).toBeVisible();
        const html = page.locator('html');
        say((await html.getAttribute('lang')) === locale, `lang=${locale}`);
        say((await html.getAttribute('dir')) === expectDir, `dir=${expectDir}`);
        say(
          (await html.getAttribute('data-theme')) === theme,
          `saved theme reaches the document: data-theme=${theme}`,
        );
        say(
          !(await page.locator('body').innerText()).includes('identity-'),
          'no raw Fluent key leaks into copy',
        );
        for (const v of await axeProblems(page)) say(false, v);
      }
      if (theme !== 'system') {
        palette[theme] = await page
          .locator('html')
          .evaluate((n) => getComputedStyle(n).backgroundColor);
      } else {
        // system must follow the device preference, like the Foundation matrix.
        await page.emulateMedia({ colorScheme: 'dark' });
        const dark = await page.locator('html').evaluate((n) => getComputedStyle(n).backgroundColor);
        await page.emulateMedia({ colorScheme: 'light' });
        const light = await page.locator('html').evaluate((n) => getComputedStyle(n).backgroundColor);
        checker(problems, `settings/${locale}/system`)(
          palette.light !== undefined && palette.dark !== undefined
            ? dark === palette.dark && light === palette.light
            : false,
          'system theme follows the device scheme',
        );
      }
    }
  }
  expect(problems).toEqual([]);
});

test('identity_keyboard_order_focus_and_error_announcements', async ({ browser, identityApp }) => {
  test.setTimeout(240_000);
  const problems: Problems = [];

  // Without scripts: full-page flows still move focus and announce refusals.
  const plain = await browser.newContext({ javaScriptEnabled: false });
  try {
    const page = await plain.newPage();
    await signIn(page, identityApp, '09120000062');
    const saySettings = checker(problems, 'settings/keyboard');
    await page.goto(`${identityApp.origin}/account/settings`);
    const reached: string[] = [];
    for (let i = 0; i < 5; ++i) {
      await page.keyboard.press('Tab');
      reached.push(
        await page.evaluate(() => {
          const a = document.activeElement as HTMLElement | null;
          if (!a) return 'none';
          return `${a.tagName.toLowerCase()}${a.getAttribute('name') ? `[name=${a.getAttribute('name')}]` : ''}`;
        }),
      );
    }
    saySettings(reached.includes('select[name=locale]'), 'Tab reaches locale');
    saySettings(reached.includes('select[name=theme]'), 'Tab reaches theme');
    saySettings(reached.includes('button'), 'Tab reaches the submit button');
    const outlined = await page.locator('#identity-locale').evaluate((n) => {
      const s = getComputedStyle(n);
      return (
        n.matches(':focus-visible') &&
        parseFloat(s.outlineWidth) > 0 &&
        s.outlineStyle !== 'none'
      );
    });
    saySettings(outlined, 'keyboard focus shows a visible indicator');

    // A refused phone change announces through the live region and marks the input.
    const sayPhone = checker(problems, 'phone/no-js');
    await page.goto(`${identityApp.origin}/account/phone`);
    await page.locator('#identity-phone-old').fill('not-a-phone');
    await page.locator('form[action="/account/phone/send-old"] button').click();
    await expect(
      page.locator('#identity-error[role=alert][data-error=invalid-number]'),
    ).toBeVisible();
    sayPhone(
      (await page.locator('#identity-phone-old').getAttribute('aria-invalid')) === 'true',
      'refused input is aria-invalid',
    );
    sayPhone(
      (await page.locator('#identity-phone-old').getAttribute('aria-describedby')) ===
        'identity-error',
      'refused input points at the announced error',
    );
    expect((await page.content()).includes('data-change="completed"'), 'refusal completed nothing').toBe(
      false,
    );
  } finally {
    await plain.close();
  }

  // With htmx the swapped refusal is focused by the delivered enhancement script.
  const enhanced = await browser.newContext();
  try {
    const page = await enhanced.newPage();
    const saySignin = checker(problems, 'sign-in/hx');
    await page.goto(`${identityApp.origin}/sign-in`);
    await page.locator('#identity-phone').fill('09120000063');
    await page.locator('form[action="/sign-in/send"] button').click();
    await expect(page.locator('#identity-code')).toBeVisible();
    const submission = identityApp.takeSubmission('primary');
    expect(Boolean(submission), 'captured sign-in OTP').toBe(true);
    const wrong = submission!.code === '000000' ? '000001' : '000000';
    const refusal = page.waitForResponse(
      (r) => r.url() === `${identityApp.origin}/sign-in/verify` && r.request().method() === 'POST',
    );
    await page.locator('#identity-code').fill(wrong);
    await page.locator('form[action="/sign-in/verify"] button').click();
    expect((await refusal).status()).toBe(422);
    await expect(page.locator(`${SIGNIN} #identity-error[role=alert][data-error=wrong-code]`)).toBeVisible();
    await expect
      .poll(() => page.evaluate(() => document.activeElement?.id ?? 'none'), { timeout: 5_000 })
      .toBe('identity-error');
    saySignin(
      (await page.locator('#identity-code').getAttribute('aria-invalid')) === 'true',
      'refused code input is aria-invalid',
    );
  } finally {
    await enhanced.close();
  }
  expect(problems).toEqual([]);
});

test('identity_text_and_controls_meet_unrounded_aa_contrast', async ({ page, identityApp }) => {
  test.setTimeout(240_000);
  const problems: Problems = [];
  await signIn(page, identityApp, '09120000064');
  for (const locale of ['fa', 'en'] as const) {
    for (const theme of ['light', 'dark'] as const) {
      await savePreferences(page, identityApp.origin, locale, theme);
      for (const path of ['/account/settings', '/account/phone/support']) {
        await page.goto(`${identityApp.origin}${path}`);
        const say = checker(problems, `${path}/${locale}/${theme}`);
        say((await page.locator('h1').count()) > 0, 'h1 present');
        say((await page.locator('button').count()) > 0, 'button present');
        for (const selector of ['h1', 'label', 'p', 'select', 'input', 'button', 'a']) {
          if ((await page.locator(`${selector}:visible`).count()) === 0) continue;
          const el = page.locator(`${selector}:visible`).first();
          let focused = false;
          if (await el.evaluate((n) => n.matches('input,select,button'))) {
            for (let i = 0; i < 24; ++i) {
              await page.keyboard.press('Tab');
              if (await el.evaluate((n) => n.matches(':focus-visible'))) {
                focused = true;
                break;
              }
            }
          }
          for (const sample of await contrastOf(el)) {
            if (sample.role === 'focus' && !focused) {
              continue; // no keyboard focus captured for this control; boundary/text still measured
            }
            if (sample.ratio < sample.min) {
              problems.push(`${path}/${locale}/${theme} ${selector} ${sample.role} ${sample.ratio} < ${sample.min}`);
            }
          }
        }
      }
    }
  }
  expect(problems).toEqual([]);
});

test('identity_no_js_forms_use_strict_csp_and_same_origin_assets', async ({ browser, identityApp }) => {
  const problems: Problems = [];
  const context = await browser.newContext({ javaScriptEnabled: false });
  const external: string[] = [];
  context.on('request', (r) => {
    if (new URL(r.url()).origin !== identityApp.origin) external.push(new URL(r.url()).host);
  });
  try {
    const page = await context.newPage();
    await signIn(page, identityApp, '09120000065');
    for (const path of ['/account/settings', '/account/privacy', '/account/phone', '/account/phone/support']) {
      const say = checker(problems, path);
      const response = await page.goto(`${identityApp.origin}${path}`);
      const csp = response?.headers()['content-security-policy'] ?? '';
      say(csp.includes("script-src 'self'"), 'script-src self');
      say(csp.includes("default-src 'self'"), 'default-src self');
      say(csp.includes("object-src 'none'"), 'object-src none');
      say(!csp.includes('unsafe-inline') && !csp.includes('unsafe-eval'), 'no unsafe keywords');
      say(response?.headers()['x-content-type-options'] === 'nosniff', 'nosniff');
      const scripts = await page.locator('script[src]').evaluateAll((nodes) =>
        nodes.map((n) => (n as HTMLScriptElement).src),
      );
      say(
        scripts.every((s) => s.startsWith(identityApp.origin)),
        'every script tag is same-origin (no CDN)',
      );
    }
    // The settings form is a real POST form and works without any script.
    await page.goto(`${identityApp.origin}/account/settings`);
    const form = page.locator('form[method=post][action="/account/settings"]');
    await expect(form).toHaveCount(1);
    await page.selectOption('#identity-locale', 'en');
    const navigation = page.waitForNavigation();
    await page.locator('form[action="/account/settings"] button').click();
    await navigation;
    await expect(page.locator('html')).toHaveAttribute('lang', 'en');
    expect(external, 'no off-origin requests').toEqual([]);
  } finally {
    await context.close();
  }
  expect(problems).toEqual([]);
});


restoreTest('identity_recovery_journey_announces_and_meets_axe', async ({ browser, identityApp }) => {
  test.setTimeout(240_000);
  const problems: Problems = [];
  const origin = identityApp.origin;
  const a = await browser.newContext();
  const b = await browser.newContext();
  try {
    const pageA = await a.newPage();
    const pageB = await b.newPage();
    await signIn(pageA, identityApp, '09120000051');
    await signIn(pageB, identityApp, '09120000051');
    const cookieA = (await a.cookies(origin)).find(({ name }) => name === USER_COOKIE)?.value ?? '';
    const cookieB = (await b.cookies(origin)).find(({ name }) => name === USER_COOKIE)?.value ?? '';
    expect(
      /^[0-9a-f]{64}$/.test(cookieA) && /^[0-9a-f]{64}$/.test(cookieB) && cookieA !== cookieB,
      'two independent bearer digests',
    ).toBe(true);
    await identityApp.beginDeletion(cookieA, cookieB);
    // Session invalidation itself is owned by identity_lifecycle.spec.ts (T063);
    // this journey exercises the recovery SURFACE after a frozen deletion.
    await identityApp.advanceToRestore();

    // Recovery: the same number verifies afresh. No DOM probe may interleave
    // between this send and its verification: scans placed there made the
    // restore verification refuse (410) in the real project across three runs,
    // while the identical ceremony without a scan passes in both projects.
    await pageA.goto(`${origin}/sign-in`);
    await pageA.locator('#identity-phone').fill('09120000051');
    await pageA.locator('form[action="/sign-in/send"] button').click();
    await expect(pageA.locator('#identity-code')).toBeVisible();
    const submission = identityApp.takeSubmission('primary');
    expect(Boolean(submission), 'replacement sign-in OTP received').toBe(true);
    await pageA.locator('#identity-code').fill(submission!.code);
    await pageA.locator('form[action="/sign-in/verify"] button').click();
    await expect(pageA).toHaveURL(`${origin}/account`);
    await expect(pageA.locator('#identity-account h1')).toBeVisible();

    // A restored browser gets a brand-new bearer; the strict same-account
    // outcome is owned by identity_lifecycle.spec.ts. The guarded fixture's
    // observation API ends the app's stdin, so it deliberately stays out of
    // this rendering journey: the app must live until the last scan.
    const fresh = (await a.cookies(origin)).find(({ name }) => name === USER_COOKIE)?.value ?? '';
    expect(/^[0-9a-f]{64}$/.test(fresh), 'restored session issued').toBe(true);
    expect(fresh === cookieA || fresh === cookieB, 'the restored bearer is brand new').toBe(false);
    // Recovered surfaces in the product default (fa/rtl).
    const say = checker(problems, 'recovery/fa');
    for (const path of ['/account/settings', '/account/privacy']) {
      await pageA.goto(`${origin}${path}`);
      const html = pageA.locator('html');
      say((await html.getAttribute('lang')) === 'fa', `${path} lang=fa`);
      say((await html.getAttribute('dir')) === 'rtl', `${path} dir=rtl`);
      for (const v of await axeProblems(pageA)) say(false, `${path} ${v}`);
    }

    // English round-trip after recovery.
    await savePreferences(pageA, origin, 'en', 'dark');
    const sayEn = checker(problems, 'recovery/en');
    sayEn((await pageA.locator('html').getAttribute('lang')) === 'en', 'lang=en after save');
    sayEn(
      (await pageA.locator('html').getAttribute('data-theme')) === 'dark',
      'saved theme reaches the document: data-theme=dark',
    );
    await pageA.goto(`${origin}/account/privacy`);
    sayEn((await pageA.locator('html').getAttribute('lang')) === 'en', 'lang=en on privacy');
    sayEn(
      (await pageA.locator('html').getAttribute('data-theme')) === 'dark',
      'saved theme reaches the document: data-theme=dark',
    );
    for (const v of await axeProblems(pageA)) sayEn(false, `privacy ${v}`);
  } finally {
    await Promise.all([a.close(), b.close()]);
  }
  expect(problems).toEqual([]);
});

test('identity_fluent_bundles_have_fa_en_key_parity', async () => {
  function bundleKeys(locale: string): Set<string> {
    const keys = new Set<string>();
    let message: string | null = null;
    for (const line of readFileSync(
      resolve(__dirname, '..', 'crates', 'web', 'locales', locale, 'console.ftl'),
      'utf8',
    ).split(/\r?\n/)) {
      if (/^\s*#/.test(line)) continue;
      const top = line.match(/^(-?[A-Za-z0-9_-]+)\s*=/);
      if (top) {
        message = top[1];
        keys.add(message);
        continue;
      }
      const attr = line.match(/^\s+\.([A-Za-z0-9_-]+)\s*=/);
      if (attr && message) keys.add(`${message}.${attr[1]}`);
    }
    return keys;
  }
  const en = bundleKeys('en');
  const fa = bundleKeys('fa');
  expect([...en].filter((k) => !fa.has(k)), 'keys missing in fa').toEqual([]);
  expect([...fa].filter((k) => !en.has(k)), 'keys missing in en').toEqual([]);
  const identity = [...en].filter((k) => k.startsWith('identity-'));
  expect(identity.length, 'identity copy exists in both bundles').toBeGreaterThan(0);
});
