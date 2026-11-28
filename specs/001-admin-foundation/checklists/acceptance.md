# Foundation operator acceptance

**Current disposition: Foundation PASS.** See the [final gate table](../evidence/phase9-final-groups.md#t491--final-foundation-acceptance) and the [engineering index](../knowledge/README.md). The pending observations below are separate from software checkpoint completion.

Record a build identifier, Device / OS and browser or assistive-tool version, locale/theme, Tester, date, steps, observed result and redacted Evidence reference for each row. A simulator or browser automation run does not fill a physical-device row. Do not attach OTPs, cookies, provisioning screens, phone numbers or key material.

| Check | Device / OS | Tester / date | Expected observation | Evidence / result |
|---|---|---|---|---|
| Physical iOS Safari with VoiceOver | — | — | Fresh OTP and passkey, accessible field labels, error announcements and focus return in FA/EN | PENDING |
| Physical Android Chrome with TalkBack | — | — | Fresh OTP and second factor, logical reading order, touch targets and usable zoom in both themes | PENDING |
| Desktop keyboard / screen reader | — | — | Complete setting review, confirmation and cancellation without pointer, visible focus and safe return | PENDING |
| Real-sample contrast and token freeze | — | — | Design owner reviews texture, opacity, all themes, FA/EN and versioned token source; attach approval | PENDING |

Production restore and full-product release are independently blocked. Record failures and retests alongside each observation; do not pre-check these rows.

## Checkpoint history (in order; only the final disposition is current)

**T491 Foundation checkpoint: FAIL.** The release image was verified in disposable infrastructure, but workspace compilation, SQLx validation, full browser projects, Python, formatting, Clippy and final-mode traceability were not all green. See the [per-gate results and isolated reruns](../evidence/phase9-final-groups.md#t491--final-foundation-checkpoint-attempted-failed). None of the pending device or owner observations above was completed by these automated runs.

T491 follow-up: unfiltered browser projects now pass (fake 12/12, real 6/6); formatting passes. Final structural checks recognize all 16 ports, both real SMS runners and the two feature graphs; final mode still rejects the unchecked checkpoint itself. Workspace compilation remains blocked on maintenance enrollment. Foundation remains **not accepted**; the physical-device rows above remain pending. See the follow-up in the Phase 9 evidence report.

Latest checkpoint: final traceability now passes with T491 unchecked. Maintenance Passkey and TOTP passed in guarded PostgreSQL, SQLx online and locked offline checks passed, Python passed 36/36, and both unfiltered browser projects passed. **Foundation remains not accepted**: CI failed the original operator-approval CLI test, shared integration setup refused before any of its 88 tests ran, and dependency policy rejected the app test's direct SQLx dependency. See [the final verification table](../evidence/phase9-final-groups.md#final-verification-with-t491-open-and-the-maintenance-prerequisite-implemented). Physical acceptance remains pending.

**Final Foundation checkpoint: PASS.** The [final gate table](../evidence/phase9-final-groups.md#t491--final-foundation-acceptance) supersedes the earlier failed checkpoint. All mandatory Foundation checks passed on the formatted tree. The physical/assistive and design-owner evidence rows remain pending. Full-product release remains blocked; production restore is closed and Test X is blocked on independent WORM infrastructure.
