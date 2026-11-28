---
name: tankhor-ports
description: Add or review a Tankhor Rust port, application-service driver or adapter; verify feature selection, direct mock calls and shared fake/real contracts.
---

# Change a boundary without leaking an adapter into the application

Use when changing a service's dependencies or a repository guarantee. For a schema/role issue use [PostgreSQL](../tankhor-postgres/SKILL.md); for a pure impact rule start in the domain, not with a new port. Prerequisites: authorized slice, [contract inventory](../../../specs/001-admin-foundation/contracts/application-ports.md), pinned Cargo/nextest. Commands below assume the repo root.

1. Identify what crosses the boundary. Domain/application own typed values, failures and behavior; SQL, network clients, signature verification, system time and random IDs live behind ports. Compare the inventory before adding a trait. The baseline is **16**, not one port per table, CLI command or helper. `TxHandle` is not another port. `app` constructs a coherent backend; `worker` and `web` call services.
2. Drive the trait's callable shape, including typed failures. Put feature/test-gated `mockall::automock` above `async_trait` as in [UnitOfWork](../../../crates/kernel/src/ports/unit_of_work.rs). Keep `mocks`/`fakes` out of defaults. Write the shared harness in `crates/testkit/src/contracts/`, then implement the fake in `crates/testkit/src/fakes/`. Use one `FakeStore` across all repositories in the transaction. Make the contract pass on the fake *before* writing the real adapter. Exercise successful values and forbidden transitions, not identical wall times or random IDs.
3. In the service mock driver assert *positive* calls on the port, arguments, counts, order where material, and refusal paths. In the separate fake driver inspect committed state after success, rollback and retry. Observe both RED before service implementation. A trait-compilation test, HTTP failure or the mere presence of `Mock…` is not a service-interaction witness. Instantiate the **same** contract on each real implementation; e.g. both Kavenegar and SMS.ir need real runners with synthetic wire endpoints.
4. Follow the exemplar [fake UoW runner](../../../crates/testkit/tests/unit_of_work_fake.rs), [real runner](../../../crates/infra-postgres/tests/integration_unit_of_work.rs), and [service driver](../../../crates/testkit/tests/application_health_uow.rs). Verify real commits through another connection. Test foreign store/type, read-only mutation, consumption exactly once and ambiguous commit as distinct outcomes. Don't expose the backend connection to business code.

```sh
cargo nextest run --locked -p testkit --features fakes --test unit_of_work_fake
cargo nextest run --locked -p testkit --features fakes --test application_health_uow
cargo nextest run --locked --profile integration -p infra-postgres --test integration_unit_of_work
python3 scripts/check-release-features.py
```

Use the [guarded fixture prerequisites](../tankhor-postgres/SKILL.md) for integration. **Worked example:** at T104, default nextest passed 33 tests; the featured run passed 34. Inspect the `required-features` for `foundation_fake_serve` in `crates/app/Cargo.toml`: it needs `dev-fakes`. Run `cargo nextest run --locked -p app --features dev-fakes --test foundation_fake_serve`. Success means the named executable case actually ran, not that fake support was added to a release. The [T104 checkpoint in the ledger](../../../specs/001-admin-foundation/tasks.md) records the historical difference. Stop if a fix needs a new cross-layer dependency, makes fake and real run different assertions, or uses a release feature to paper over test discovery.
