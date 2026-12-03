# T015 — real user-purpose cryptography

Revision: `059f977421dfe4f858b07c23c675ade2958625be+worktree`. Witness: IdentityCrypto, FR-IDN-03/04. The same shared suite had passed on the fake at T011. All Cargo test commands used `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true`.

| Command | Exit | Selected / executed | Observation |
| --- | ---: | ---: | --- |
| `cargo nextest run --locked -p infra-auth --test identity_crypto` (before the adapter) | 101 | 1 registered / 0 | E0432, unresolved `infra_auth::identity_crypto`; compile-only RED. |
| `cargo nextest run --locked -p infra-auth --test identity_crypto` | 0 | 1 / 1 | `identity_crypto_contract_user_auth` passed; run `208d6723-5da3-45b9-8d45-74ba5fd5cc53`. |
| `cargo nextest run --locked -p infra-auth --all-features` | 0 | 11 / 11 | RFC 4231 known vector, shared user contract and Foundation crypto tests passed; run `feb6b38e-3e4a-4b38-9057-dbc2cc91fd27`. |

The adapter uses separate HMAC-SHA256 subkeys and fixed-size constant-time tag comparison, record-bound AES-256-GCM envelopes, and the existing cryptographically secure random source. The contract exercised challenge/purpose separation, tampering, and redacted errors. Clippy (`-p infra-auth --all-targets --all-features -- -D warnings`) and `git diff --check` exited 0.
