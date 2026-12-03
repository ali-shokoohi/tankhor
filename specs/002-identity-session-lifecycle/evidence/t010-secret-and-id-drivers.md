# T010 — shared user crypto, SMS and ID drivers

Revision: `059f977421dfe4f858b07c23c675ade2958625be` + worktree through T010.
Trace: `IdentityCrypto`, user `SmsSender`, extended `IdGenerator`.

| Command (both with `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true`) | Exit | Registered / executed | Observed result |
| --- | ---: | ---: | --- |
| `cargo nextest run --locked -p testkit --features fakes --test identity_secrets_fake` | 101 | 2 / 0 | E0432: the user crypto and SMS fake adapters do not yet exist. |
| `cargo nextest run --locked -p testkit --features fakes --test id_generator_fake --test identity_port_shapes` | 101 | 11 / 0 | Four intended E0599 diagnostics: the generator trait has none of the account, user session, user challenge or deletion request allocation methods. The testkit library failed before the callable/mock and runner binaries built. |

The SMS contract checks lossless leading-zero digits and a single submission on each of the four scripted outcomes. Crypto tests check record and purpose binding, tamper refusal and redaction. The ID suite checks concrete UUIDv7 types and freshness; the fake runner and direct callable tests also check sanitized exhaustion. Passing assertions are still due at T011.
