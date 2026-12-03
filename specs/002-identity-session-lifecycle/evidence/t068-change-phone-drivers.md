# T068 — ordinary phone-change drivers (mock + fake), first drive of purpose-aware issuance

**Requirement:** FR-IDN-10 / SC-05. **Tasks:** write `crates/testkit/tests/mock_change_phone.rs`
(6 bodies) and `crates/testkit/tests/fake_change_phone.rs` (3 bodies); register both as
`required-features = ["fakes"]` targets in `crates/testkit/Cargo.toml`. No behavior is
claimed here; the `ChangePhone` service and `RequestOtp::execute_change` land at T069.

## Compile-only RED (intended missing behavior)

Command (after registration; also run identically before the final harness import fix):
`CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test mock_change_phone --test fake_change_phone --status-level fail`

Result: exit 101. Per binary the diagnostics are exactly the two intended classes and
nothing else (`… due to 2 previous errors` for each of `mock_change_phone` and
`fake_change_phone`; log `/tmp/opencode/t068-red-final.log`):

1. `E0432: unresolved imports identity::application::change_phone,
   identity::application::request_otp::ChangeSendRequest` — the change service module and
   the change-issuance request type do not exist.
2. `E0599: no method named execute_change found for struct RequestOtp<'a>` — purpose-aware
   issuance is not implemented.

Registered bodies: 6 mock + 3 fake. Executed: 0 (intended compile-only RED — zero bodies;
a prior intermediate run additionally showed one harness-only `put_origin` trait-import
error in the fake file, which was a driver defect, fixed before this final run).

## What the drivers fix for T069

`ChangePhone { uow, accounts, sessions, otps, clock, crypto }` — no origins, no id
generator, no settings repository: the ordinary rebind structurally cannot sign anyone in,
create/merge accounts, take origins or fetch profiles. Input carries the bearer, the
expected current `phone_version`, **both** proof ids together with the exact challenge ids
that produced them, and the replacement number as text. Ordered effects asserted by the
mock Sequence: begin → bearer/session/account locks → clock → lock **both** change proofs
→ purpose/scope validation (sign-in purpose, consumed, expired, cross-flow or
cross-account scope all refuse before anything else can proceed) → phone-version equality
(mismatch = `Conflict`, no challenge locks) → lock the old challenge (must be *Consumed*,
bound `OldPhone(scope)`, digest bytes equal the presented old proof id, phone equal to the
scope and the account's current digest — "changed old phone" refuses here) → lock the new
challenge (same pattern for `NewPhone(scope)`) → digest the caller's replacement string
and require it to equal the number the new challenge actually proved (proving Y then
writing X refuses) → lock the replacement's phone slot (held by any account = `Conflict`,
proofs stay unconsumed) → encrypt the replacement under the record-bound
`protect_phone(account, …)` → consume both proofs → `rebind_phone` on the SAME account id
with the expected phone version → commit → `Changed { account }`. Every refusal path rolls
back and asserts `rebind_phone`/`consume_change_proof`/`commit` never happen; unauthorized
bearers never reach a proof lock.

Discovery recorded honestly: the real `IdentityCrypto::protect_phone` takes the account id
and encrypts record-boundly, so a caller-supplied `PhoneRecord` was rejected as a design;
proofs alone do not remember which number was verified, hence both challenge ids are inputs
and the service re-checks each consumed challenge (digest-bytes binding ties proof →
challenge → number). `FakeOtpRepository`/PostgreSQL adapters must keep the consumed
challenge rows readable for this re-check (contract obligation verified at T069, not here).

Fake bodies additionally prove on one shared `FakeStore`: ordinary old+new change with real
captured digits through `execute_change` → `VerifyChangeOtp` → `ChangePhone` changes the
number on the same account id exactly one `phone_version` step, consumes exactly both
proofs, leaves sessions/accounts/preferences/generation untouched and refuses replay
(consumed proofs) and re-verification (consumed challenges); sign-in grants no proof;
changing into a second live account's number conflicts with every stored value unchanged
and both proofs still live; expired proofs, a stale expected version, and a proof for a
different number each refuse, after which a clean pair still succeeds once.

## Issuance deferral closed here

This is the first drive of the `RequestOtp::execute_change` path deferred from T066
(recorded in `t066-change-otp-service.md`): the mock asserts the exact send chain
(`inspect_send` with the explicit `OldPhone(scope)` binding → charge → typed challenge id
→ `issue_otp` → `digest_otp` → `issue_challenge` → primary reserve → commit → single submit
→ recorded outcome) with `accounts.lock_phone`/`resolve_verified_phone`/`lock_account`
**never** called — a replacement claimant need not possess or be the live holder of the old
number to receive the new-number challenge. T069 implements `execute_change` plus the
`admit`/`observe` refactor (browser/operation parameters instead of `&SendRequest`; the
public `SendRequest` stays 4-field so existing drivers/web call sites are untouched).
