import { test as base, expect } from '@playwright/test';
import { withConsole, withIdentity, withRestore, type ConsoleFixture, type IdentityFixture, type IdentityOutcomes, type RestoreFixture } from './backend';

export const identityTest = base.extend<{ identityApp: IdentityFixture; identityOutcomes: IdentityOutcomes }>({
  identityOutcomes: [{ primary: 'accepted', secondary: 'accepted' }, { option: true }],
  identityApp: async ({ identityOutcomes }, use, info) => withIdentity(info.project.name, identityOutcomes, use),
});

export const restoreTest = base.extend<{ identityApp: RestoreFixture }>({
  identityApp: async ({}, use, info) => withRestore(info.project.name, use),
});

// Each test gets its own authenticator; Chromium performs the credential operations.
export const test = base.extend<{ virtualAuthenticator: void; consoleApp: ConsoleFixture; fakeEligibility: 'pending-passkey'|'enrolled-totp' }>({
  fakeEligibility: ['enrolled-totp', {option:true}],
  consoleApp: async ({fakeEligibility}, use, info) => withConsole(info.project.name, use, fakeEligibility),
  virtualAuthenticator: async ({ page, context }, use) => {
    const cdp = await context.newCDPSession(page);
    try {
      await cdp.send('WebAuthn.enable');
      const { authenticatorId } = await cdp.send('WebAuthn.addVirtualAuthenticator', {
        options: {
          protocol: 'ctap2', transport: 'internal', hasResidentKey: true,
          hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true,
        },
      });
      try {
        await use();
      } finally {
        await cdp.send('WebAuthn.removeVirtualAuthenticator', { authenticatorId });
      }
    } finally {
      await cdp.detach();
    }
  },
});

export { expect };
