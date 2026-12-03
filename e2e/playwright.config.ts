import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: '.',
  testMatch: '**/*.spec.ts',
  workers: 1,
  retries: 0,
  reporter: 'list',
  projects: [
    { name: 'setup', testMatch: 'setup/*.spec.ts', testIgnore: 'setup/identity-fixture.spec.ts' },
    { name: 'fake', testMatch: ['**/backend-smoke.spec.ts','**/fake-registration.spec.ts','**/admin-foundation.spec.ts','**/browser_focus.spec.ts','**/browser_contrast.spec.ts','**/browser_reflow.spec.ts','**/accessibility.spec.ts','setup/identity-fixture.spec.ts','identity_signin.spec.ts','identity_sessions.spec.ts','identity_settings.spec.ts','identity_accessibility.spec.ts','identity_restore_setup.spec.ts','identity_lifecycle.spec.ts'], use: { launchOptions: {args:[
      '--host-resolver-rules=MAP console.example.test 127.0.0.1',
      ...(process.env.E2E_TLS_SPKI ? [`--ignore-certificate-errors-spki-list=${process.env.E2E_TLS_SPKI}`] : []),
    ]} } },
    { name: 'real', testMatch: ['**/backend-smoke.spec.ts','**/admin-foundation.spec.ts','**/accessibility.spec.ts','setup/identity-fixture.spec.ts','identity_signin.spec.ts','identity_sessions.spec.ts','identity_settings.spec.ts','identity_accessibility.spec.ts','identity_restore_setup.spec.ts','identity_lifecycle.spec.ts'], use: { launchOptions: {
      args: process.env.E2E_TLS_SPKI ? [`--ignore-certificate-errors-spki-list=${process.env.E2E_TLS_SPKI}`] : [],
    } } },
  ],
  use: { browserName: 'chromium', trace: 'off', screenshot: 'off', video: 'off' },
});
