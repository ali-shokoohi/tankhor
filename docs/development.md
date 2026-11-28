# Tankhor — developer toolchain

Use this guide to prepare a workstation and choose the correct Foundation operator role. Requirements and decisions live in the [source registry](README.md). For a symptom-to-test procedure use the [engineering index](../specs/001-admin-foundation/knowledge/README.md); for a previously measured result use the [final checkpoint](../specs/001-admin-foundation/evidence/phase9-final-groups.md#t491--final-foundation-acceptance).

## Pinned versions

| Tool | Version | Verify with |
| --- | --- | --- |
| Rust toolchain (rustc/cargo) | 1.98.1, edition 2024 | `rustc --version` (selected by `rust-toolchain.toml`) |
| rustfmt / clippy / llvm-tools | from the 1.98.1 toolchain | `rustup component list --installed --toolchain 1.98.1` |
| cargo-nextest | **0.9.151** (exact; setup scripts are experimental) | `cargo nextest --version` |
| cargo-deny | 0.20.2 | `cargo deny --version` |
| cargo-llvm-cov | 0.9.1 | `cargo llvm-cov --version` |
| cargo-mutants | 27.1.0 | `cargo mutants --version` |
| sqlx-cli | 0.9.0 | `cargo sqlx --version` |
| Python | 3 (3.14 verified); standard library only | `python3 --version` |
| Docker Engine / Compose | 29.x / v5.x | `docker --version`, `docker compose version` |
| Node.js / npm | 26.11.1 / 11.20.0 | `node --version`, `npm --version` |
| just | 1.59.0 | `just --version` |

Playwright and axe are test-only npm packages under `e2e/` and are set up separately,
before the browser suite is built.

## Installation

```sh
rustup toolchain install 1.98.1 --profile minimal \
  --component rustfmt --component clippy --component llvm-tools-preview
cargo install cargo-nextest --version 0.9.151 --locked
cargo install cargo-deny --version 0.20.2 --locked
cargo install cargo-llvm-cov --version 0.9.1 --locked
cargo install cargo-mutants --version 27.1.0 --locked
cargo install sqlx-cli --version 0.9.0 --locked --no-default-features --features rustls,postgres
cargo install just --version 1.59.0 --locked
```

Install Node.js 26.11.1 from the official release archive
(`node-v26.11.1-linux-x64.tar.xz`, checked against the release `SHASUMS256.txt`), and put
its `bin/` directory on `PATH` ahead of any system Node.

Do not install a newer cargo-nextest: the integration profile uses experimental setup
scripts, and their configuration syntax is pinned to 0.9.151.

## Verification

Run every command in the table above before running any task that uses that tool. A
missing or mismatched tool blocks setup; it is never a failing test.

For the **full** disposable integration profile, also set `TANKHOR_TEST_OPERATOR_PYTHON` to the private interpreter prepared with the hash-pinned operator package in [Quickstart §1](../specs/001-admin-foundation/quickstart.md#1-prerequisites). Use `just test-tools` before the guarded Cargo/IDE runner. If nextest refuses shared setup, check ownership, the live-run lease and authenticated readiness before diagnosing any Rust assertion; see [the PostgreSQL procedure](../.opencode/skills/tankhor-postgres/SKILL.md).

## Admin Foundation operations

For a disposable, process-local Console, use a debug build on loopback:

```sh
TANKHOR_ENV=development TANKHOR_ADAPTERS=fake TANKHOR_HTTP_BIND=127.0.0.1:8080 \
TANKHOR_HTTP_MAX_BODY_BYTES=65536 TANKHOR_HTTP_MAX_INFLIGHT=16 \
cargo run --locked -p app --features dev-fakes -- serve
```

The store starts unseeded and disappears at exit. No database, object store or SMS vendor credentials are needed. For an authenticated synthetic journey use `E2E_JOURNEY=J5_foundation_safe_change_and_recovery python3 e2e/run-backend.py fake`; replace `fake` with `real` to use the guarded disposable PostgreSQL fixture and local SMS receiver. The runner owns initialization, network isolation and teardown.

### Protected real-mode configuration

Set `TANKHOR_ADAPTERS=real`. Supply `TANKHOR_MIGRATION_DATABASE_URL` only to the migration process. Supply a restricted, non-owner `DATABASE_URL` for seed, serve and worker. Load secrets through protected deployment configuration, with tracing disabled; never pass credentials as command arguments. On a fresh developer Compose database a DBA must first create the migration SQL's `tankhor_fixture_runtime` grantee as a restricted `NOLOGIN` role and grant membership to `tankhor_runtime`. The developer initializer creates the logins, not that grantee. Never give runtime schema ownership or migration credentials.

```sh
cargo run --locked -p app -- migrate
cargo run --locked -p app -- seed-foundation --system-id "$SYSTEM_ID" --operation-id "$SEED_OPERATION_ID"
```

Use assigned UUIDv7 IDs. Repeat seed with the same IDs to verify an idempotent no-op; it must not reset edited values. Seed creates no administrator. For approved empty-registry bootstrap only, supply `TANKHOR_BOOTSTRAP_PHONE` from protected input and run `provision-admin --operator-id "$OPERATOR_ID" --owner-authorized`. Enrollment and a second factor are still required.

Run `cargo run --locked -p app -- serve` and `cargo run --locked -p app -- worker` separately. Real access requires `TANKHOR_AUTH_ENCRYPTION_KEY` (32 bytes as 64 hex digits), `TANKHOR_AUTH_KEY_ID`, `TANKHOR_RP_ID` and exact HTTPS `TANKHOR_AUTH_ORIGIN`. Configure Kavenegar URL, key, template and SMS.ir URL, key, numeric template and parameter via the corresponding `TANKHOR_KAVENEGAR_*` and `TANKHOR_SMS_IR_*` settings; set `TANKHOR_SMS_TIMEOUT_SECONDS`. For validation point the real adapters at local synthetic providers only.

Supply finite `TANKHOR_{OTP,PRIMARY_PROOF,CEREMONY,ENROLLMENT,SESSION_IDLE,SESSION_ABSOLUTE}_TTL_SECONDS`, `TANKHOR_OTP_MAX_ATTEMPTS`, `TANKHOR_OTP_INTAKE_CAPACITY` and `TANKHOR_{SUBJECT_RATE,ORIGIN_RATE}_{MAX_ATTEMPTS,WINDOW_SECONDS}`. Braces denote separate variables. The production listener is private; `TANKHOR_TRUSTED_PROXY_IPS` identifies the final trusted HTTPS peers which overwrite `X-Real-IP` (quickstart §6). `TANKHOR_RESTORE_GATE` identifies the externally controlled absolute gate path. Missing or closed production gates refuse startup. Keep production restore closed.

Release build: `cargo build --locked --release -p app --no-default-features`; check `python3 scripts/check-release-features.py`. Production rejects fake selection. Release excludes `dev-fakes`, `fakes` and `mocks`.

### Initial registry verification

| Key | Default |
|---|---|
| buyer_temp_photo_days | 14 |
| studio_temp_upload_days | 30 |
| studio_auto_draft_days | 30 |
| account_recovery_days | 30 |
| studio_max_cards | 50 |
| buyer_max_permanent_photos | 5 |
| upload_max_mb | 15 |
| upload_min_shortest_edge_px | 512 |
| generation_max_attempts | 3 |
| upload_formats | JPEG, PNG, WebP, HEIC |

Verify `partner_widget_api`, `percentage_rollout`, `per_user_usage_limits`, `ticketing`, `external_notifications` and `paid_share_billing` are all OFF / NotDelivered. Use the [physical device and assistive evidence form](../specs/001-admin-foundation/checklists/acceptance.md) before claiming operator acceptance.
