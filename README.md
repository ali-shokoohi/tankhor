# Tankhor · تن‌خور

Tankhor is a Persian-first product for Iranian shoppers and clothing sellers. The product plan lets a shopper preview a brand’s garments on their own photo and a seller create advertising images and videos from product photos, using one account and token wallet. **What runs in this repository today is the Admin Foundation**: the bilingual Console that controls how administrators sign in, review changes, publish configuration and investigate its history.

راهنمای فارسی: قابلیت پذیرفته‌شدهٔ این مخزن «زیرساخت پنل مدیریت» است. برای راه‌اندازی محلی از بخش [Quick start](#quick-start) و برای وضعیت تحویل از [گزارش نهایی پذیرش](specs/001-admin-foundation/evidence/phase9-final-groups.md#t491--final-foundation-acceptance) شروع کنید. پذیرش این زیرساخت به معنی مجوز انتشار کل محصول نیست.

## Project status

| Decision | Recorded status | Evidence |
|---|---|---|
| Feature 001: Admin Foundation | **PASS** — T001–T491 complete. All 25 mandatory gate invocations passed; final traceability passed again after T491 was checked. | [Final gate table](specs/001-admin-foundation/evidence/phase9-final-groups.md#t491--final-foundation-acceptance) |
| Full-product launch | **BLOCKED** — Foundation covers its part of J5, not all five product journeys, all nine guardrails or the outstanding launch sign-offs. | [Release inventory checker](scripts/check-release-readiness.py) · [Product launch criteria](docs/tankhor-prd.md#16-launch-readiness-go--no-go) |
| Production restore | **CLOSED** — fixture results do not establish that production workers are fenced or that approvals survive rollback of both databases. Test X needs independently administered immutable (WORM) storage. | [Restore boundaries](.opencode/skills/tankhor-restore/SKILL.md) |

## Quick start

### Sign in to the local Console (manual walkthrough)

Run the following from the repository root with the [pinned Rust toolchain](rust-toolchain.toml). The first build needs the locked Cargo dependencies. This **development-only, loopback** fixture seeds the registry and enrolls a synthetic administrator with a test authenticator. No PostgreSQL, real phone, SMS provider or authenticator app is needed. If another fake server is using port 8080, stop it first; stopping it discards its in-memory data.

**Terminal 1:** start the server and leave it running. Wait for `TANKHOR_LISTENING 127.0.0.1:8080`.

```sh
SQLX_OFFLINE=true TANKHOR_ENV=development TANKHOR_ADAPTERS=fake \
TANKHOR_LOCAL_FIXTURE=enrolled-totp \
TANKHOR_FIXTURE_OPERATOR_ID=019a53a0-0000-7000-8000-000000000099 \
TANKHOR_HTTP_BIND=127.0.0.1:8080 \
TANKHOR_HTTP_MAX_BODY_BYTES=65536 TANKHOR_HTTP_MAX_INFLIGHT=16 \
cargo run --locked -p app --features dev-fakes -- serve
```

**Terminal 2:** from the same repository root, print the synthetic phone number from the [fixture that enrolls the admin](crates/app/src/composition/local_fixture.rs). Copy the whole number, including `+`.

```sh
grep -oP 'let phone = SecretBytes::new\(b"\K\+[0-9]+' crates/app/src/composition/local_fixture.rs
```

1. Open [admin sign-in in Persian](http://127.0.0.1:8080/console/sign-in?lang=fa) or [English](http://127.0.0.1:8080/console/sign-in?lang=en). Use `127.0.0.1:8080` throughout. `/console` is the shell, not the sign-in form or a dashboard.
2. Enter the fixture phone and request a code **once**. On the next form, enter **the same phone again** and the six ASCII digits `987002`. This is the first manual SMS code after a fresh `enrolled-totp` start: setup already used `987001`. A newly issued code advances the sequence; no SMS is sent to a real phone.
3. On the separate authenticator form, enter `654322`. Do not enter this in the SMS field. These values are only for the fresh local fixture, not production credentials.
4. If you land on **Administrators / مدیران**, sign-in succeeded. The UUID below the invitation form is a listed admin ID, not another login code. Inviting anyone is optional. In the **same browser**, open [Settings](http://127.0.0.1:8080/console/settings?lang=fa), [Flags](http://127.0.0.1:8080/console/flags?lang=fa), or [Audit](http://127.0.0.1:8080/console/audit?lang=fa). Try saving a draft for `upload_max_mb`: the live value stays unchanged until the reviewed draft is approved and published.

**If sign-in fails:** a `401` on a protected page before sign-in is expected. A `403` on a form submission does not by itself mean a temporary ban: open a fresh sign-in page in a private window on the exact origin above, rather than resubmitting an old form or switching to `localhost`. Type the codes as six digits without spaces or hidden direction marks. If you need to replay the exact first-login sequence after repeated requests, restart the fixture **only if it is OK to lose its data**, then start with a fresh sign-in page.

**Shell only:** omit both `TANKHOR_LOCAL_FIXTURE` and `TANKHOR_FIXTURE_OPERATOR_ID` to run the unseeded fake. It has no pre-enrolled administrator, and `/api/v1/health` returning `503` is expected in that mode. Do not expose either fake mode outside loopback or use it for persistent management.

### Run the automated browser journey

To exercise the same management flows automatically, use the guarded browser runner. Follow the [browser prerequisites](.opencode/skills/tankhor-browser-fixtures/SKILL.md) first: the runner uses Linux network namespaces, the pinned Playwright Chromium shell and local synthetic SMS. The `real` project also requires Docker and the PostgreSQL fixture tools.

```sh
E2E_JOURNEY=J5_foundation_safe_change_and_recovery python3 e2e/run-backend.py fake
E2E_JOURNEY=J5_foundation_safe_change_and_recovery python3 e2e/run-backend.py real
```

Each command builds the selected executable, provisions disposable state and drives the delivered HTML forms. The real project uses a fresh PostgreSQL database per test. Neither project needs live vendor credentials. For persistent **development** storage, role provisioning, protected inputs and the separate `migrate`, `seed-foundation`, `serve` and `worker` commands, follow the [developer runbook](docs/development.md#protected-real-mode-configuration).

## What the Foundation does

### Administrator access

- **Sign-in:** a phone OTP establishes a short-lived, browser-bound primary proof. A verified passkey or enrolled TOTP factor is required for a full Console session. A provider accepting an SMS does not prove delivery or authenticate its recipient.
- **Provisioning and recovery:** the operator can provision the first administrator only when the roster is empty. After that, invitation and ordinary recovery require another authorized administrator. Recovery invalidates the target’s old sessions and factors without signing out the administrator who performed it.
- **Browser security:** mutating forms validate CSRF and origin. The Console serves scripts, fonts and styles locally under a strict Content Security Policy. Production documentation, assets and schema access require administrator authentication. See the [HTTP contract](specs/001-admin-foundation/contracts/http-ui.md) for cookie, redirect and error behavior.

### Settings, flags and audit

A setting moves through **draft → impact preview → approval → publication**. For example, proposing a change to `upload_max_mb` from 15 to 16 leaves the live limit at 15. Publication requires approval of the exact revision and a still-current baseline. Rollback creates a **new draft** for review; it does not erase history or immediately change the live limit. A scheduled change is rechecked when due. An unavailable impact count is shown as unknown, never as zero affected items.

The registry has [ten settings with defined defaults and bounds](specs/001-admin-foundation/data-model.md#2-exact-initial-registry). Six capability flags start **OFF / NotDelivered**: `partner_widget_api`, `percentage_rollout`, `per_user_usage_limits`, `ticketing`, `external_notifications` and `paid_share_billing`. A flag’s presence in the Console does not establish that its feature exists.

Security-sensitive changes commit their audit records in the same transaction as the action. An administrator can search the append-only history by actor, action, subject and time. The [J5 acceptance record](specs/001-admin-foundation/evidence/t475-j5.md) follows a change through publication and reviewed rollback, then checks that a recovered administrator’s previously valid browser cookie is denied.

### Console and API surfaces

| Path | Purpose |
|---|---|
| `/console` · `/console/sign-in` | Server-rendered Persian/English shell and administrator sign-in. |
| `/console/settings` · `/console/flags` | Inspect live values, prepare changes and see capability readiness. |
| `/console/admins` · `/console/audit` | Protected administrator management and audit investigation. |
| `/api/v1/health` | Sanitized readiness response; distinguishes ready from unavailable or unseeded storage. |
| `/api/v1/openapi.json` · `/api/docs` | Versioned schema and locally served Swagger UI. The Console management flows are HTML forms. |

The UI supports Persian RTL and English LTR with light, dark and system themes. Full-page form submissions remain usable without htmx; an administrator with an enrolled TOTP factor can sign in without JavaScript. Browser acceptance covers keyboard focus, rendered contrast, reflow and axe. [Physical-device and assistive-technology observations](specs/001-admin-foundation/checklists/acceptance.md) are tracked separately.

## How the repository fits together

Tankhor uses a Rust workspace with ports and adapters. **`app` is the composition root**: it chooses one consistent backend for the whole process. Both the web handlers and the worker invoke application services, so a scheduled publication must satisfy the same business rules as an interactive one.

| Location | Responsibility |
|---|---|
| [`crates/kernel`](crates/kernel) | Shared checked IDs, errors, locale, clock and ID ports, and the transaction handle. |
| [`crates/admin`](crates/admin) | Domain rules, use cases and port contracts for access, settings, flags, publication and audit. |
| [`crates/infra-postgres`](crates/infra-postgres) | PostgreSQL repositories, SQLx queries, migrations and restricted-role integration tests. |
| [`crates/infra-auth`](crates/infra-auth) · [`crates/infra-sms`](crates/infra-sms) · [`crates/infra-system`](crates/infra-system) | WebAuthn/TOTP and secret protection, Kavenegar/SMS.ir transports, system clock and IDs. |
| [`crates/web`](crates/web) · [`crates/worker`](crates/worker) · [`crates/app`](crates/app) | Axum routes, Askama templates, Fluent copy and local assets; background execution; executable configuration and wiring. |
| [`crates/testkit`](crates/testkit) · [`e2e`](e2e) | Shared contracts, transactional fakes and owned PostgreSQL fixtures; browser projects, virtual authenticators and accessibility tests. |
| [`deploy`](deploy) · [`scripts`](scripts) · [CI workflows](.github/workflows) | Digest-pinned release image and development Compose stack; architecture, dependency, design, quality and readiness checks. |

The [application contracts](specs/001-admin-foundation/contracts/application-ports.md) describe the 16 ports and their transaction boundaries. Shared contracts run against both the fake and real adapters; service mocks check interactions that an end-state assertion alone cannot see. Release builds exclude test adapters.

## Testing and verification

Use the [feature quickstart](specs/001-admin-foundation/quickstart.md) to install the pinned tools and prepare the isolated operator-test interpreter used by the full integration suite. Run from the repository root with an unrelated `DATABASE_URL` **unset**; the fixture launcher provisions and scopes its own database credentials.

| What to check | Command |
|---|---|
| Unit, mock, fake and HTTP tests with the repository’s test features | `just test` |
| Fixture setup itself | `cargo nextest run --locked --profile fixture-bootstrap -p testkit` |
| Shared PostgreSQL integration profile | `cargo nextest run --locked --profile integration --features app/dev-fakes --no-fail-fast` |
| SQLx metadata after a query change; then freshness and locked offline compilation | `just sqlx-prepare` followed by `just sqlx-check` |
| Complete fake and real browser projects | With `E2E_JOURNEY` unset, run `python3 e2e/run-backend.py fake` and `python3 e2e/run-backend.py real` |
| Rust formatting, lint and dependency policy | `cargo fmt --check` · `cargo clippy --locked --all-targets --all-features -- -D warnings` · `cargo deny check` |
| Task-to-test and port evidence | `python3 scripts/check-test-traceability.py --mode final` |

For a result to compare against, the **recorded** final run passed 396/396 feature-enabled CI tests, 88/88 integration tests, 12/12 fake browser cases, 6/6 real browser cases and 7/7 isolated browser setup cases. Those are distinct invocations; a focused test or a discovered test name is not a substitute for running the full profile. The [final gate table](specs/001-admin-foundation/evidence/phase9-final-groups.md#t491--final-foundation-acceptance) gives the complete commands, coverage and exit codes.

## Where to go next

- **Understand the product:** start with the [authoritative source registry](docs/README.md), then the [PRD](docs/tankhor-prd.md) for product behavior or the [technical specification](docs/tankhor-technical-spec.md) for implementation constraints.
- **Make a change:** read the [repository rules](AGENTS.md), [constitution](.specify/memory/constitution.md) and [Foundation specification](specs/001-admin-foundation/spec.md). Follow the test-first workflow and keep fake, real and browser evidence distinct.
- **Find a worked example:** the [Foundation engineering index](specs/001-admin-foundation/knowledge/README.md) maps its nine phases and 491 tasks to code, tests and evidence. For end-user sign-in, phone changes and recovery, use the [identity lifecycle skill](.opencode/skills/tankhor-identity-lifecycle/SKILL.md); the other [project-local OpenCode skills](.opencode/skills) cover Console access, PostgreSQL fixtures, audit and restore.
