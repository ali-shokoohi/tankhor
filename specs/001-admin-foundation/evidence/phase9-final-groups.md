# Phase 9 verification from T478

Commands run in `/home/ali/Projects/self/tankhor` with `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0` for Cargo and browser runners.

- T478/T479: `E2E_JOURNEY=rendered_console_text_and_focus_meet_unrounded_contrast python3 e2e/run-backend.py fake`. Public shell and sign-in samples initially passed. With the authenticated settings list included, 1 failed (exit 1): the dark `.tk-setting-row a` rendered text ratio was **1.9041574691787828**, below 4.5. `console.css` now gives main-content links the generated primary-text role. Same browser case passed (1/1, exit 0); `cargo nextest run --locked -p web --features admin/mocks --status-level fail` passed 94/94, zero skipped. The test compares unrounded WCAG luminance ratios on actual flat rendered layers; text uses 4.5 or 3 depending on size, boundaries and focused outlines use 3. No raw colour or threshold change.
- T480/T481: `E2E_JOURNEY=console_reflows_without_clipping_at_supported_viewports python3 e2e/run-backend.py fake` measured delivered setting form, populated audit table and open modal in FA and EN at 360, 768, 1024, 1440 and 320 CSS px (1280 at 400% equivalent). RED: audit page spanned 1172 px at 360, with cells outside the viewport (exit 1). Fixed table layout, logical inline sizing and wrapping in `console.css`; identical test GREEN, 1/1 (exit 0). Full web nextest 94/94, zero skipped (`13436ea4`).
## T482 — authenticated browser acceptance (blocked)

`e2e/accessibility.spec.ts` was registered for the fake and real projects in `e2e/playwright.config.ts`; `e2e/run-backend.py` selects each named case in isolation. For each row below the exact command was `E2E_JOURNEY=<case> CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 python3 e2e/run-backend.py <backend>`, once with `fake` and once with `real`, from the repository root.

| Case | Fake | Real PostgreSQL |
|---|---|---|
| `console_locale_theme_keyboard_and_axe_matrix` | 1 failed, exit 1; 24 cells exercised | 1 failed, exit 1; 24 cells exercised |
| `no_js_totp_and_no_htmx_management` | 1 passed, exit 0 (2.8 s) | 1 passed, exit 0 (5.8 s) |
| `swagger_initializes_under_strict_csp_without_external_requests` | 1 failed, exit 1 | 1 failed, exit 1 |

No missing matrix combinations: both backends exercised FA/EN × light/dark/system × 360/768/1024/1440. On the authenticated upload-size editor, after typing `16`, the delivered navigation led to the shell preference form. Every preference POST returned **403**, expected **303**; the browser did not return to the editor with its unsaved value. These were the only matrix assertion differences. This does not isolate the reason for the 403 or establish that fixing the status alone would preserve form state. The no-JS cases completed OTP/TOTP authentication, opened the protected audit page and submitted a draft and preview without htmx.

On both backends the authenticated browser loaded Swagger, fetched the matching local schema and rendered the health operation. Capture installed before docs navigation reported no off-origin attempts, but **one `style-src-elem` CSP violation** in each run, expected none. The directive alone does not identify the offending element. CSP was not relaxed.

T482 remains the first unchecked task. The two failures require focused web-layer diagnostics and production repairs beyond the acceptance driver named in T482 (tasks.md:978). No T483–T491 work or final gate result is claimed. All 491 IDs were checked for exact order and uniqueness. Production restore remains closed; independent WORM Test X remains blocked.

### T482 authorized repair and verification

Authenticated editor diagnostic: correct origin and URL encoding, but the shell submitted an empty browser-bound CSRF field; middleware rejected it before the preference handler. `E2E_JOURNEY=authenticated_editor_preference_handoff python3 e2e/run-backend.py fake`: first 403 instead of 303, then 1 passed. The editor now submits its actual validated CSRF and safe unsaved fields through native form association and rehydrates the safe fields after redirect. Live version and value were unchanged and no draft POST occurred. The authenticated shell also uses its browser context. Swagger’s standalone topbar logo inserted an inline SVG stylesheet; the local initializer now uses BaseLayout. The real renderer and unchanged CSP remain in use. Focused `swagger_initializer_uses_layout_without_inline_svg_styles` tests the delivered initializer.

For each backend `fake` and `real`, `E2E_JOURNEY=<case> python3 e2e/run-backend.py <backend>` (environment above): `console_locale_theme_keyboard_and_axe_matrix` passed 1/1 on each (24/24 cells each, 31.9s/33.8s); `no_js_totp_and_no_htmx_management` passed 1/1 on each (2.9s/5.9s); `swagger_initializes_under_strict_csp_without_external_requests` passed 1/1 on each (3.1s/6.1s). All six exits 0. No missing combination, critical or observed AA violation in the tested editor matrix. Both Swagger runs verified matching schema, rendered GET health operation, no CSP violations or off-origin attempts. `cargo nextest run --locked -p web --features admin/mocks --status-level fail`: 95/95, zero skipped. T482 complete.
### T483/T484 — quality policy verified; kernel below the required floor

`python3 -m unittest discover -s scripts/tests -p test_quality_gates.py -v` ran `test_quality_gates_enforce_decided_coverage_without_invented_thresholds`. RED: exit 1, one failure, `no executable quality policy for present crates`. After implementing `scripts/check-quality-gates.py` and wiring coverage into `.github/workflows/ci.yml` and mutations into `.github/workflows/nightly.yml`, the identical command passed 1/1 (exit 0). The driver checks the exact 90% per-crate boundary, report-only treatment of other crates, and per-survivor reviews for delivered wallet/generation domain mutations.

`CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_LLVM_COV_TARGET_DIR=/tmp/opencode/t484-cov python3 scripts/check-quality-gates.py coverage --required-only` exited **1**. The six kernel tests passed, zero skipped (run `037566c6-359f-4dc0-ab7d-9eecc4052855`); actual source-line coverage was **198/256 (77.34375%)**, below 90%. Breakdown: `error.rs` 67/72; `ids.rs` 32/32; `locale.rs` 34/43; `ports/unit_of_work.rs` 65/109. With the same denominator, at least 231 lines must be covered. No exclusions or threshold changes were applied.

`python3 scripts/check-quality-gates.py mutation` exited 0 and reported wallet and generation **not delivered; evidence outstanding**. No mutation runner or survivor review was exercised on those absent crates. Identity coverage likewise remains outstanding. T483/T484 remain unchecked as a pair: the checker enforces the policy, but the Foundation kernel does not yet satisfy it. T484 names the checker and workflows, not new kernel test drivers. The smallest scope extension is test-only coverage for existing kernel behavior, beginning with `TxHandle` ownership, failed extraction without consumption, finished-handle guards and diagnostic redaction. No kernel production change is proposed. T485–T491 and the final checkpoint were not run.
### T483/T484 — measured coverage after authorized test-only extension

`rejected_borrows_and_takes_preserve_the_owned_transaction` checked typed failures for foreign stores and incorrect payload types, payload preservation after a failed take, rejection after consumption, and diagnostic redaction. The added regression passed on first execution; no behavioral RED observed. `cargo nextest run --locked -p kernel --features mocks --test unit_of_work_port --status-level pass` passed 2/2. `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_LLVM_COV_TARGET_DIR=/tmp/opencode/t484-cov python3 scripts/check-quality-gates.py coverage --required-only` exited 0: **237/256 (92.578125%)**, up from 198/256, 7 tests passed, none skipped (`46aa1691`). The policy unittest result above is separate. No production change, exclusion or mutation result for an undelivered crate. T483/T484 complete.
### T485/T486 — release readiness

`python3 -m unittest discover -s scripts/tests -p test_release_readiness.py -v` failed on the missing release checker, then passed 1/1 after adding `scripts/check-release-readiness.py` and `.github/workflows/release-readiness.yml`. The live `python3 scripts/check-release-readiness.py` command exited **1 (BLOCKED)**: nine named guardrails, five full-product journeys, 35 unchecked launch items and eight restore blockers. Passing the policy test proves refusal, not release approval. The foundation browser job is configured for nightly/pre-release; a hosted run is not claimed.

### T487/T488 — operator documentation

`python3 -m unittest discover -s scripts/tests -p test_development_docs.py -v`: initially failed on missing `--features dev-fakes` instructions, then passed 1/1. Updated `docs/development.md` and `quickstart.md` with protected configuration, role separation, the idempotent seed command with both IDs, initial defaults, six OFF flags and release exclusions. `checklists/acceptance.md` records physical-device, assistive and token-freeze checks as pending. Under the reduced-debug Cargo environment, `env -u DATABASE_URL SQLX_OFFLINE=true cargo test --locked -p app --features dev-fakes --test integration_seed_foundation -- --nocapture` passed 1/1; `cargo nextest run --locked -p app --features dev-fakes --test fake_serve --status-level fail` passed 6/6, zero skipped (`64bf6bc7`). These were disposable real-role seed and isolated fake-executable checks, not release-image tests.

### T489/T490 — release-image verification blocked

`python3 -m unittest discover -s scripts/tests -p test_deployment.py -v` initially failed on the missing release image recipe. Added digest-pinned stages in `deploy/Dockerfile` (locked release build, no default features, final user `65532:65532`) and separate migrate, seed, serve and worker commands in the optional release profile of `deploy/compose.yml`. The default developer Compose configuration regression passed 1/1. Release-profile configuration inspection confirmed the four separate commands with restricted user, read-only runtime, dropped capabilities and no published ports. These are configuration checks only.

After implementation the identical deployment command exited **1** (one test, one failure, 900.301 s). BuildKit failed while fetching the official `rust:1.98.1-bookworm@sha256:93ce27a88655056a51dbdd8f5f2d7ddc071c7b0070fb288a37b5a285fc83971e` builder layer `sha256:47495189b3619615361bf1ba54a703b2a44cb7d76757ae1cd6a77d4f845bd357`: `read: connection reset by peer`. Rust compilation was not reached. No verified release image, runtime UID, database commands or image-layer secret exclusion result was obtained. Retry the same deployment test after the Docker daemon can retrieve the exact pinned layers. T489/T490 remain unchecked. T491 was not run; no final traceability or workspace PASS is claimed. Production restore remains CLOSED; Test X remains BLOCKED.
### T489/T490 — isolated base-image preflight after the transfer reset

Used the deployment test’s `default` Docker context and local `default` builder (`docker` driver), platform `linux/amd64`. The daemon reported no configured registry mirrors. The exact Rust image was absent from the daemon image store; cache inspection did not identify a usable copy at that pin. The Debian runtime had a BuildKit cache entry and the PostgreSQL fixture was present in the daemon store.

- **Builder:** one bounded `timeout --kill-after=10s 300s docker --context default buildx build --builder default --platform linux/amd64 --network none --progress plain --output type=cacheonly <disposable-context>` with the exact Rust `FROM` above and `RUN rustc --version && cargo --version`. Exit 1 after 21.0 s. During `[internal] load metadata`, BuildKit’s HTTPS GET to `production.cloudfront.docker.com` returned `403 Forbidden`. The signed URL is omitted. This is a different failure from the earlier layer-transfer reset: the toolchain command did not execute, so readable Rust layers were not verified.
- **Runtime:** same builder/platform, cache-only build from the exact pinned Debian image, `USER 65532:65532`, `RUN id && cat /etc/debian_version`: exit 0, actual output `uid=65532 gid=65532 groups=65532`, Debian `12.15`. This verifies the base, not the Tankhor release image.
- **Fixture:** `docker --context default run --rm --pull=never --network none --platform linux/amd64 postgres:16-alpine@sha256:16bc17c64a573ef34162af9298258d1aec548232985b33ed7b1eac33ba35c229 postgres --version`: exit 0, PostgreSQL 16.14.

No approved alternate source containing the exact Rust pin was identified for this builder. The deployment suite was not repeated; no release compilation, application container execution, image-layer credential check, or T491 gate was reached. Restore the default builder’s authorized access to the Docker Hub content endpoint, or supply the identical pinned image and layers to that builder via an approved cache. Preserve the pins and TLS verification. T489/T490 remain unchecked; Foundation checkpoint unverified; full-product release remains blocked.

### T489/T490 — authorized mirror and verified release image

The owner subsequently authorized `artifactory.services.didenegar.local/hub/rust` at the **same** `1.98.1-bookworm` image digest `sha256:93ce27a88655056a51dbdd8f5f2d7ddc071c7b0070fb288a37b5a285fc83971e`. Using the default context and builder on linux/amd64, the bounded cache-only build fetched and extracted the layers (including the previously interrupted 213.84 MB layer). Its network-disabled `RUN rustc --version && cargo --version` returned 1.98.1 for both tools, exit 0. Only the builder reference changed; the runtime and fixture pins stayed fixed.

`python3 -m unittest discover -s scripts/tests -p test_deployment.py -v`: `test_deployment_uses_release_binary_and_restricted_runtime_identity` **1 passed**, exit 0 in 320.045 s. The test built the release image, used its offline OpenAPI output, checked its non-root identity and refusal of production fake selection, migrated a disposable database, and seeded twice with restricted credentials (10 settings, 6 flags). The worker connected and the server returned ready using the internal fixture network. No production commands ran. Additional local image inspection found three layers; beyond the pinned Debian base the file payloads were the CA bundle and release binary. The selected private-key and synthetic credential markers were absent; fixture credentials were generated after the build. The inspection image tag and temporary archive were removed. T489/T490 complete.

### T491 — final Foundation checkpoint attempted; **failed**

Commands ran from `/home/ali/Projects/self/tankhor`. This table records results from the checkpoint run, including the failures; isolated reruns do not replace full-profile results.

| Gate | Observed result |
|---|---|
| Default `cargo nextest run`, `just test`, feature-enabled CI nextest, integration nextest with `app/dev-fakes` | All exited 101 compiling unfinished maintenance enrollment drivers; **zero test bodies executed** in these invocations. Missing interfaces include `domain::restore_grant`, `FakeState::restore_enrollment_grants`, and `finish_maintenance` for Passkey/TOTP. |
| `cargo nextest run --profile fixture-bootstrap -p testkit` | 2 passed, 0 skipped. |
| `just sqlx-prepare`, `just sqlx-check` | Both exited 1 during all-target workspace compilation on the maintenance drivers. The freshness recipe did not reach its offline leg. The separate `SQLX_OFFLINE=true cargo check --locked --workspace --all-targets --all-features` exited 101. SQLx freshness is unverified. |
| `python3 -m unittest discover -s scripts/tests` | Exit 1. 29 tests ran in 401.462 s; 12 profile-inventory subtest failures. |
| Guarded full Playwright projects: `python3 e2e/run-backend.py fake` / `real` | Fake: 11 passed, 1 failed (reflow timed out checking the urgent checkbox). Identical isolated reflow case passed 1/1 in 10.8 s. Real: 1 passed, 5 failed at fixture bootstrap: `provision-admin` could not provision again against the database reused by the full-project invocation. These five failures are not five observed authentication rejections. |
| Isolated real backend and browser setup | J5, the 24-cell accessibility/axe matrix, no-JS TOTP/no-htmx management and authenticated Swagger each passed in a separate guarded real invocation (1/1 each). Playwright setup bridge/axe passed 7/7. |
| `cargo fmt --check`; full-feature Clippy with `-D warnings` | Formatting exit 1 (including `crates/app/src/foundation.rs`). Clippy exit 101: `items_after_statements` for `LiveGrant` in `crates/infra-postgres/src/admin_repository.rs:84`. |
| Dependency, architecture, design, release-feature and diff checks | `cargo deny check`, `scripts/check-architecture.py`, `scripts/check-design-values.py`, `scripts/check-release-features.py` and `git diff --check` exited 0. |
| Kernel coverage and applicable mutation checks | Kernel 237/256 executable lines (92.578125%), 7 tests passed, exit 0. Wallet, generation and identity absent. Mutation applicability exited 0; no wallet/generation mutation run or survivor review is claimed. |
| Locked release build and OpenAPI | Optimized build exited 0 in 5m 04s; offline release-binary export exited 0 and its diff against `docs/openapi.json` was empty. |
| `python3 scripts/check-test-traceability.py --mode final` | Exit 1, 42 diagnostics. The checker did not recognize three Playwright titles, reported missing direct mock evidence across the 16 ports and missing shared runner links (including both real SMS adapters), flagged the real feature graph, and reported the unchecked T491. Its feature-graph result disagrees with the dedicated release-feature check. The required final inventory **did not pass**; these diagnostics alone do not establish that the implementations are absent. |
| `python3 scripts/check-release-readiness.py` | Exit 1, full product **BLOCKED**: 9 guardrails, 5 product journeys, 35 launch checklist items and 8 restore blockers. |

**Disposition:** T491 remains unchecked. The first workspace build blocker is the mismatch between the preserved maintenance finish tests and the implemented grant/proof interfaces. No test was skipped to clear it. The remaining independent gate failures above require their own verification. Physical-device and assistive acceptance remain pending; production restore stays closed, including Test X pending independent WORM infrastructure.

### T491 follow-up — maintained enrollment boundary, browser isolation and traceability

The fresh direct command `cargo test --locked -p testkit --features fakes --test fake_finish_passkey_enrollment --test fake_finish_totp_enrollment` exited 101; zero test bodies ran. `domain::restore_grant` and `FakeState::restore_enrollment_grants` are stale fixture references. `finish_maintenance` is genuinely absent on both services. The fixtures construct an ordinary invited target and primary proof, run ordinary begin, then attach a grant. The implemented grant, in contrast, is issued to a deactivated target. Swapping a field would falsely authenticate that target. Application ports §2 (lines 43–48) requires the target’s phone OTP and a target-matching one-use ceremony; §7 explicitly limits coordinator evidence to local statement verification. Data model lines 174–193 describe the *ordinary* path to an audited full session. The separate restricted entry would have to verify a fresh target OTP delivered only to an independently reconciled contact, bind the proof and factor ceremony to the live grant/browser/target/epoch, and consume them atomically without activation or full session. This is prerequisite feature work, not a checkpoint edit. Both preserved drivers remain in the inventory.

`cargo test --locked -p testkit --features fakes --test fake_request_admin_otp restore_grant_does_not_authorize_ordinary_enrollment_sms -- --exact`: exit 0, 1 passed, 2 filtered. Guarded `cargo test --locked -p infra-postgres --test integration_admin_repository -- --nocapture`: exit 0, 3 passed. Neither exercises maintenance finish. `cargo fmt --check` initially exited 1; `cargo fmt --all` then `cargo fmt --check` exited 0. Full `cargo clippy --locked --all-targets --all-features -- -D warnings` initially flagged `LiveGrant` after statements; moving the row type to module scope fixed that diagnostic. The rerun exited 101 compiling the unfinished maintenance driver.

T491 browser follow-up — /home/ali/Projects/self/tankhor

Real RED: python3 /tmp/opencode/t491-browser-runs/two-real.py real (pre-fix guarded runner copy, adding only backend-smoke.spec.ts accessibility.spec.ts --grep 'authenticated_editor_preference_handoff$|isolated executable accepts a fresh browser authentication$' to its inner Playwright argv). 1 worker, 1 passed, 1 failed: preference handoff passed; backend-smoke failed at withConsole -> provision-admin before the second browser journey. Same migrated DB was reused for fresh admin enrollment. Log: t491-browser-runs/red.log.
Repair: outer runner migrates one private template; each real withConsole requests a new clone before seed/provision/worker/serve. The allocator accepts no command, URL or database name; only the fixture owner creates/drops DBs. Browser/app get runtime access only. ExitStack drops all clones, then the template, including after Playwright assertion failure.

Earlier fake failure: /tmp/opencode/t491-final/fake-browser.log:50-76. The 30000ms *whole-test* deadline expired inside locator('#publish-form [name=urgent]').check(), after navigation returned 200 for the authenticated, approved change and the html lang assertion passed. The required checkbox (name=urgent, value=true) resolved visible, enabled and stable, and scroll-into-view finished. No completed click or checked state was reported; #publish-change.click() and opening the dialog in that iteration had not been reached. The log identifies neither locale nor viewport, and does not report obstruction. Earlier isolated recheck passed in 9.7s (t491-final/fake-reflow-recheck.log). Added named locale/width Playwright steps for subsequent diagnosis; no timeout/selection/retry/assertion change.
Full fake: env -u E2E_JOURNEY python3 e2e/run-backend.py fake — exit 0, 12/12 passed (1.6m), including the unmodified 30s-deadline reflow journey in 10.4s. Log: /tmp/opencode/t491-browser-runs/fake.log.
Real GREEN: env -u E2E_JOURNEY python3 /tmp/opencode/t491-browser-runs/two-real.py real (same diagnostic selection, updated runner) — 2/2 passed (11.0s), exit 0. Log: /tmp/opencode/t491-browser-runs/green.log.
Full real: env -u E2E_JOURNEY python3 e2e/run-backend.py real — exit 0, 6/6 passed (1.1m), including the locale/theme/keyboard/axe matrix, safe-change/recovery journey, and backend-smoke. Log: /tmp/opencode/t491-browser-runs/real.log.

#### T491 traceability checker follow-up

**Final result: exit 1, one violation: `T491: final requires completed task`.** The 41 source/graph misclassifications are resolved. T491 requires the final command to pass, while final mode requires every task, including T491, to be completed. No exception or prior completion was assumed. No task state was changed. This is structural evidence, not a claim to have executed the Rust or browser suites.

##### Before/after

| Diagnostic class | `/tmp/opencode/t491-final/trace.log` | After |
|---|---:|---:|
| Browser drivers T476, T478, T480: registered Playwright test titles | 3 | 0 |
| Missing shared fake runner (concrete argument / typed harness) | 7 | 0 |
| Missing shared real runner (including the separate SMS adapters) | 14 | 0 |
| Missing positive application-service mock interaction | 16 | 0 |
| Default app build polluted by workspace metadata's dev feature union | 1 | 0 |
| T491 incomplete | 1 | 1 |
| **Total** | **42** | **1** |

##### Source witnesses

Every row has the declared public port trait, ordered mockall/async-trait attributes, fake and real `impl`s. Each pair of runners calls the same named generic suite. The mock column is one linked positive expectation on the mock passed to the service, with a matching operation on the service's typed dependency. `process_one` reaches `send_otp` via `issue_and_deliver` → `submit_committed` on `RequestAdminOtp`. The `SettingsRepository` and `FlagRepository` expectations run once in the authorized iteration of `[true, false]` and zero times in the other iteration.

| Port | Shared suite | Fake implementation / runner | Real implementation / runner | Positive service interaction (driver) |
|---|---|---|---|---|
|Clock|clock_contract|FixedClock / clock_fake.rs|SystemClock / clock.rs|GetEnrollment::execute_browser → now (T196)|
|IdGenerator|id_generator_contract|SequenceIdGenerator / id_generator_fake.rs|SystemIdGenerator / id_generator.rs|SeedFoundation::execute → next_version_id (T317)|
|UnitOfWork|unit_of_work_contract|FakeUnitOfWork / unit_of_work_fake.rs|PostgresUnitOfWork / integration_unit_of_work.rs|RequestAdminOtp::execute → commit (T151)|
|HealthProbe|health_probe_contract|FakeHealthProbe / health_probe_fake.rs|PostgresHealthProbe / integration_health_probe.rs|get_health → check (T083)|
|AuditRepository|audit_repository_contract|FakeAuditRepository / audit_repository_fake.rs|PostgresAuditRepository / integration_audit_repository.rs|Publish::execute → append (T375)|
|AdminRepository|admin_repository_contract|FakeAdminRepository / admin_repository_fake.rs|PostgresAdminRepository / integration_admin_repository.rs|RequestAdminOtp::process_one → find_by_identity (T151)|
|AdminCredentialRepository|admin_credential_repository_contract|FakeAdminCredentialRepository / admin_credential_repository_fake.rs|PostgresAdminCredentialRepository / integration_admin_credential_repository.rs|BeginPasskey::execute → lock (T157)|
|SessionStore|session_store_contract|FakeSessionStore / session_store_fake.rs|PostgresSessionStore / integration_session_store.rs|BeginPasskey::execute → read_pending (T157)|
|OtpChallengeRepository|otp_challenge_repository_contract|FakeOtpChallengeRepository / otp_challenge_repository_fake.rs|PostgresOtpChallengeRepository / integration_otp_challenge_repository.rs|RequestAdminOtp::execute → admit (T151)|
|RateLimitRepository|rate_limit_repository_contract|FakeRateLimitRepository / rate_limit_repository_fake.rs|PostgresRateLimitRepository / integration_rate_limit_repository.rs|RequestAdminOtp::execute → increment (T151)|
|AdminAuthenticator|admin_authenticator_contract|FakeAdminAuthenticator / admin_authenticator_fake.rs|RealAdminAuthenticator / authenticator_contract.rs|RequestAdminOtp::execute → protect (T151)|
|SmsSender|sms_sender_contract|FakeSmsSender / sms_sender_fake.rs|KavenegarSender / kavenegar.rs; SmsIrSender / sms_ir.rs|RequestAdminOtp::process_one → send_otp (T151)|
|SettingsRepository|settings_repository_contract|FakeSettingsRepository / settings_repository_fake.rs|PostgresSettingsRepository / integration_settings_repository.rs|ListSettings::execute → list (T320)|
|FlagRepository|flag_repository_contract|FakeFlagRepository / flag_repository_fake.rs|PostgresFlagRepository / integration_flag_repository.rs|ListFlags::execute → list (T323)|
|ChangeRepository|change_repository_contract|FakeChangeRepository / change_repository_fake.rs|PostgresChangeRepository / integration_change_repository.rs|SaveDraft::execute → draft (T335)|
|PublicationRepository|publication_repository_contract|FakePublicationRepository / publication_repository_fake.rs|PostgresPublicationRepository / integration_publication_repository.rs|Publish::execute → for_change (T375)|

Fake runners are in `crates/testkit/tests/`. Real runners are in `crates/infra-{system,postgres,auth,sms}/tests/`. Totals: 16/16 ports, 16/16 fake runners, 17/17 real runners, 16/16 positive service mock interactions. Both SMS real runners use their own harness's `Sender` associated type.

##### Commands and outcomes

All commands ran with working directory `/home/ali/Projects/self/tankhor`.

- RED before checker edits: `PYTHONPATH=scripts/tests python3 -m unittest test_port_inventory.PortInventoryTest.test_bound_runner_and_service_evidence test_port_inventory.PortInventoryTest.test_app_features_are_not_unified_with_dev_dependencies test_traceability.TraceabilityTest.test_playwright_driver_requires_active_named_registration` — 0 passed / 3 failed. Valid examples incorrectly yielded `Clock: FakeClock lacks shared fake runner`, `Clock: direct positive service mock interaction missing`, `real feature graph includes testkit/mocks/fakes`, and `T001: driving test symbol missing: driving_test`. Log: `/tmp/opencode/t491-trace-red.log`.
- Further RED: `PYTHONPATH=scripts/tests python3 -m unittest test_port_inventory.PortInventoryTest.test_factory_runner_requires_return_type_and_registered_suite_call test_port_inventory.PortInventoryTest.test_positive_loop_case_and_bound_service` — 0/2 passed: `AssertionError: False != True`. The fixture for a dev graph missing one owning context's `mocks` also failed before its fix (`test_each_port_owning_context_needs_mocks_on_dev_graph`: expected missing-feature error, got `[]`).
- GREEN: `PYTHONPATH=scripts/tests python3 -m unittest test_traceability test_port_inventory` — 8 passed / 0 failed. Log: `/tmp/opencode/t491-trace-fixtures.log`. Negative variants remove artifacts for every port, remove the second SMS runner, alter the harness type/instance/factory, remove registration, replace service/receiver/call, set zero expectation counts, use a false-only matrix, remove required dev features or leak them into default dependencies.
- `cargo tree --offline --manifest-path Cargo.toml -p app -e normal,build --target all --prefix none -f '{p}|{f}'` — resolves with app/admin/kernel `default`, no testkit or `mocks/fakes/dev-fakes`. Same command plus `--features app/dev-fakes` — resolves with `app: default,dev-fakes`, `testkit: contracts,fakes`, `admin: default,mocks`, `kernel: default,mocks`. 2/2 graph checks passed.
- `python3 scripts/check-test-traceability.py --mode partial` — exit 0, zero violations. `python3 scripts/check-test-traceability.py --mode final` — exit 1, exactly one violation; `/tmp/opencode/t491-trace-after.log`.
- Repository changes: `scripts/check-test-traceability.py`, `scripts/tests/test_traceability.py`, `scripts/tests/test_port_inventory.py`. Structural verification used actual working-tree source and Cargo resolution; parent graph generation verified at `2026-11-25T09:45:18Z` before edits.

No deviations. No task marked complete. Next/open task: **T491**, pending resolution of its self-completion requirement and the parent's other checkpoint evidence.

No complete checkpoint rerun: compilation is still blocked. SQLx preparation/freshness, the locked offline leg, the full Python suite and other final gates were not rerun after the independent fixes. Earlier failed workspace/Python results are historical, not newly measured. Owner decision needed on the separately scoped maintenance prerequisite and on final validation of an in-progress T491 (require T001–T490 checked; permit checking T491 only after every gate passes). Production restore CLOSED; external acceptance and independent WORM Test X pending.

### Final verification with T491 open and the maintenance prerequisite implemented

**Checkpoint rule.** The owner approved requiring all 491 identities in order and T001–T490 complete, with T491's checkmark an outcome rather than a prerequisite. `python3 -m unittest discover -s scripts/tests -p test_traceability.py -v` passed 3 tests after the regression failed against the old rule. `python3 scripts/check-test-traceability.py --mode final` exited 0 on the unchecked T491 inventory; the port, runner, positive mock and feature checks still apply.

**Separate maintenance decision.** The initial locked test build of `fake_finish_passkey_enrollment` and `fake_finish_totp_enrollment` exited 101 on missing types/methods; zero assertions ran then. The repaired fixtures start with a deactivated target and an issued grant. The private service uses the independent contact and dedicated synthetic sender, verifies a fresh OTP, and carries its approval-specific purpose through the one-use factor ceremony. There is no ordinary intake or full-session grant in this flow. `cargo test --locked -p testkit --features fakes --test fake_finish_passkey_enrollment --test fake_finish_totp_enrollment` passed **6/6**. The ordinary-OTP isolation regression passed separately (1 passed, 2 filtered).

`env -u DATABASE_URL SQLX_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 TANKHOR_TEST_OPERATOR_PYTHON=/tmp/opencode/t474-operator.aak6nNzh/venv/bin/python cargo test --locked -p app --features dev-fakes --test integration_maintenance_enrollment -- --nocapture` passed **2/2**: `approved_maintenance_passkey_finish_is_atomic_and_single_use` and `approved_maintenance_totp_finish_is_atomic_and_single_use`. For each factor, fresh restricted-role reads after competing finishes and replay found one spent grant, one target credential, one completion audit distinct from the original issuance event, zero full sessions and zero live pending proofs. The target was still deactivated at epoch 7. The injected failure left the grant unspent, one retryable pending ceremony, and no credential or completion event. This is disposable application-history evidence, not production restore or rollback-resistance evidence.

| Fresh T491 gate | Result |
|---|---|
| Default nextest / `just test` / feature CI | All exited 100 with the same **executed** failure: `signed_restore_approval_for_a_is_refused_for_b_before_database_access` asserted `restore approval command is missing`. Default: 101 passed, 1 failed, 287 unrun; `just test`: 76 passed, 1 failed, 319 unrun; CI: 395 passed, 1 failed, zero skipped. The test invokes `restore-authorize-enrollment` with the original operator manifest; the implemented private receiver consumes the separate coordinator statement. |
| Fixture bootstrap / full integration | Bootstrap 2/2, exit 0. Full integration profile exit 105: `fixture-runner: shared setup refused`; **0 of 88** selected tests executed (178 binaries excluded by profile). Focused guarded PostgreSQL results above are not a full-profile pass. |
| SQLx | `just sqlx-prepare` and `just sqlx-check` both exited 0 on disposable migrated databases. The latter executed and passed `SQLX_OFFLINE=true cargo check --locked --workspace --all-targets --all-features`. |
| Python / unfiltered browsers | `python3 -m unittest discover -s scripts/tests`: **36/36** in 583.382 s, exit 0. Guarded fake project **12/12**, real **6/6**, isolated setup bridge/axe **7/7**, all exit 0. |
| Formatting / Clippy / structural checks | `cargo fmt --check`, locked full-feature all-target Clippy with `-D warnings`, architecture, release-feature, design, final traceability and diff checks all exited 0. |
| Dependency policy | `cargo deny check` exited **2**: bans rejects the direct `app` dev-dependency on `sqlx` used by the new integration driver. Advisories, licenses and sources passed. No waiver added. |
| Coverage / mutation / release binary | Kernel **237/256** lines (92.578125%), 7/7 tests. No applicable delivered wallet/generation mutation run. Locked optimized release build, offline OpenAPI export and comparison all exited 0. |
| Full-product readiness | Exit 1, **BLOCKED**. Physical-device and assistive evidence remain pending. |

Foundation verdict: **FAIL**. T491 is unchecked. Resolve the original-approval CLI contract, restore the shared integration fixture, and keep SQLx-based test inspection behind a permitted dependency boundary before another final run. Production restore remains CLOSED; Test X remains BLOCKED on independent WORM infrastructure.

### T491 — final Foundation acceptance

The three remaining blockers were resolved before the complete run below.

1. The original operator approval CLI previously failed `signed_restore_approval_for_a_is_refused_for_b_before_database_access` because the command was missing. Its focused locked test now passes with matching-target, separately signed mismatch, and invalid-signature controls. The command verifies the original manifest bytes against a separately pinned operator key and protected expected bindings. Its only successful result is `operator approval validated`; it neither accesses storage nor calls coordinator apply.
2. Shared integration initially refused setup (exit 105; zero of 88 tests ran). The labelled local fixture could not authenticate the protected DB credentials. Lease-scoped `just test-down` and normal setup replaced the stale fixture without bypassing readiness. The resulting 87/88 run exposed a separate audit test assumption: an FK rejects bare TRUNCATE before the trigger. The test now verifies both the FK refusal and the trigger refusal with CASCADE. Worker fixture database names also distinguish parallel scenarios.
3. `cargo deny check` identified an impermissible direct SQLx dev-dependency in `app`. Testkit now performs the maintenance inspection on fresh restricted-role connections; application output is not used as a substitute. The guarded app maintenance and restore-apply targets passed 3/3 together, and the dependency policy passed without exceptions.

Final run on the formatted tree in `/home/ali/Projects/self/tankhor`: `SQLX_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`, with external `DATABASE_URL` and journey selectors unset and the isolated fixture operator interpreter supplied. Individual logs and status records: `/tmp/opencode/t491-owner-final.HAAz1Q7g/`. Counts below are per invocation, not additive.

| Command | Exit | Result |
|---|---:|---|
| `cargo nextest run --locked --status-level fail` | 0 | 389/389 |
| `just test` | 0 | 396/396 |
| `cargo nextest run --locked --profile ci --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks --no-fail-fast --status-level fail` | 0 | 396/396 |
| `cargo nextest run --locked --profile fixture-bootstrap -p testkit --status-level fail` | 0 | 2/2 |
| `cargo nextest run --locked --profile integration --features app/dev-fakes --no-fail-fast --status-level fail` | 0 | Setup passed; 88/88 executed, zero skipped |
| `just sqlx-prepare` | 0 | Disposable migrated schema; workspace metadata prepared |
| `just sqlx-check` | 0 | Online freshness passed; recipe then ran the locked offline all-target/all-feature check |
| `cargo check --locked --workspace --all-targets --all-features` | 0 | Standalone locked offline check passed |
| `python3 e2e/run-backend.py fake` | 0 | 12/12 unfiltered |
| `python3 e2e/run-backend.py real` | 0 | 6/6 unfiltered |
| `env PLAYWRIGHT_BROWSERS_PATH=/tmp/opencode/tankhor-pw-browsers unshare -Urn sh -c 'ip link set lo up && exec node e2e/node_modules/playwright/cli.js test -c e2e/playwright.config.ts --project=setup'` | 0 | 7/7 isolated bridge/axe |
| `python3 -m unittest discover -s scripts/tests` | 0 | 36/36 in 482.459 s, including disposable deployment integration |
| `env CARGO_LLVM_COV_TARGET_DIR=/tmp/opencode/t484-cov python3 scripts/check-quality-gates.py coverage --required-only` | 0 | Kernel 237/256 source lines (92.578125%), 7/7 tests |
| `python3 scripts/check-quality-gates.py mutation` | 0 | Wallet and generation undelivered; no mutation run claimed |
| `cargo build --release --locked -p app --bin app --no-default-features` | 0 | Locked optimized executable built |
| `target/release/app openapi` | 0 | Offline schema exported |
| `diff -u docs/openapi.json /tmp/opencode/t491-owner-final.HAAz1Q7g/openapi.log` | 0 | No difference from docs/openapi.json |
| `cargo fmt --check` | 0 | Passed |
| `cargo clippy --locked --all-targets --all-features -- -D warnings` | 0 | Passed |
| `cargo deny check` | 0 | Advisories, bans, licenses and sources passed |
| `python3 scripts/check-architecture.py` | 0 | Passed |
| `python3 scripts/check-release-features.py` | 0 | Passed |
| `python3 scripts/check-design-values.py` | 0 | Passed |
| `python3 scripts/check-test-traceability.py --mode final` | 0 | Passed before T491 was marked |
| `git diff --check` | 0 | Passed |
| `python3 scripts/check-release-readiness.py` | 1 | Full product BLOCKED: 9 guardrails, 5 journeys, 35 launch checklist items, 8 restore blockers |

All 25 Foundation gate invocations passed. The separate full-product readiness refusal is expected and remains binding. No future-crate coverage, physical-device acceptance, live-worker fencing, WORM rollback resistance, production restoration or deployment is inferred. The six optional capabilities remain OFF / NotDelivered.

Post-completion verification: with T491 checked, `python3 scripts/check-test-traceability.py --mode final` passed (exit 0). Inventory: all 491 IDs unique, ordered and checked.
