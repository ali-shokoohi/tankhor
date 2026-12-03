//! T068: direct-mock driver for ordinary phone change and purpose-aware change issuance.
//! The service module `identity::application::change_phone` and `RequestOtp::execute_change`
//! do not exist until T069, so this driver is a registered intended compile-only RED.
use std::net::{IpAddr, Ipv4Addr};

use identity::{
    application::{
        change_phone::{ChangeInput, ChangeOutcome, ChangePhone},
        request_otp::{ChangeSendRequest, RequestOtp, SendResult, SendStep},
    },
    domain::{
        analytics::{DISPATCH_PRIMARY, derive_event_key},
        otp::OtpPolicy,
    },
    ports::{
        AccountRecord, AccountState, AnalyticsEvent, Bearer, BindingDigest, ChallengeRecord,
        ChallengeState, ChangeProof, ChangeProofId, ChangeScope, EncryptedPhone,
        MockAccountRepository, MockAnalyticsRepository, MockIdentityCrypto, MockOtpRepository,
        MockRateLimiter, MockSessionRepository, MockSmsSender, NetworkRateKey, OperationKey,
        OtpBinding, OtpCode, OtpDigest, PhoneDigest, PhoneRateKey, PhoneRecord, Preferences,
        ProviderSlot, RateDecision, RatePolicy, RatePurpose, SendInspection, SessionDigest,
        SessionRecord, SubmissionOutcome,
    },
};
use kernel::{
    ids::{AccountId, UserChallengeId},
    locale::{Locale, Theme},
    ports::{
        clock::MockClock,
        id_generator::MockIdGenerator,
        unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
    },
};
use mockall::Sequence;
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const CODE: &str = "012345";
const PHONE_INPUT: &str = "09120001234";
const REPLACEMENT_INPUT: &str = "09120009999";
const BROWSER: BindingDigest = BindingDigest::new([1; 32]);
const SESSION: SessionDigest = SessionDigest::new([41; 32]);
const PHONE_CURRENT: PhoneDigest = PhoneDigest::new([43; 32]);
const PHONE_REPLACEMENT: PhoneDigest = PhoneDigest::new([22; 32]);
const PHONE_PROVED_ELSEWHERE: PhoneDigest = PhoneDigest::new([24; 32]);
const PHONE_SUPERSEDED: PhoneDigest = PhoneDigest::new([49; 32]);
const PHONE_RATE: PhoneRateKey = PhoneRateKey::new([3; 32]);
const NETWORK_RATE: NetworkRateKey = NetworkRateKey::new([4; 32]);
const OLD_PROOF: ChangeProofId = ChangeProofId::new([20; 32]);
const NEW_PROOF: ChangeProofId = ChangeProofId::new([21; 32]);
const FLOW: OperationKey = OperationKey::new([30; 32]);
const SEND_OP: OperationKey = OperationKey::new([31; 32]);

fn account_id() -> AccountId {
    "019a53a0-0000-7000-8000-000000000041".parse().unwrap()
}

fn other_id() -> AccountId {
    "019a53a0-0000-7000-8000-000000000042".parse().unwrap()
}

fn old_challenge() -> UserChallengeId {
    "019a53a0-0000-7000-8000-000000000061".parse().unwrap()
}

fn new_challenge() -> UserChallengeId {
    "019a53a0-0000-7000-8000-000000000062".parse().unwrap()
}

fn issuance_challenge() -> UserChallengeId {
    "019a53a0-0000-7000-8000-000000000051".parse().unwrap()
}

fn bearer() -> Bearer {
    Bearer::from_bytes([42; 32])
}

fn encrypted_replacement() -> EncryptedPhone {
    EncryptedPhone::from_envelope(vec![23; 64])
}

fn scope_with(phone: PhoneDigest, flow: OperationKey) -> ChangeScope {
    ChangeScope {
        account: account_id(),
        phone_version: 1,
        phone,
        flow,
    }
}

fn proof(id: ChangeProofId, binding: OtpBinding, expires_at: OffsetDateTime) -> ChangeProof {
    ChangeProof {
        id,
        binding,
        expires_at,
        consumed_at: None,
    }
}

fn fresh(id: ChangeProofId, binding: OtpBinding) -> ChangeProof {
    proof(id, binding, NOW + Duration::minutes(5))
}

/// One consumed change challenge whose digest bytes equal its proof identity.
fn consumed_challenge(
    id: UserChallengeId,
    phone: PhoneDigest,
    binding: OtpBinding,
    digest: [u8; 32],
) -> ChallengeRecord {
    ChallengeRecord {
        id,
        phone,
        browser: BROWSER,
        binding,
        digest: OtpDigest::new(digest),
        expires_at: NOW + Duration::minutes(2),
        resend_at: NOW + Duration::SECOND,
        attempts_left: 3,
        state: ChallengeState::Consumed,
        operation: SEND_OP,
    }
}

fn old_challenge_ok(scope: ChangeScope) -> ChallengeRecord {
    consumed_challenge(
        old_challenge(),
        scope.phone,
        OtpBinding::OldPhone(scope),
        [20; 32],
    )
}

fn new_challenge_ok(scope: ChangeScope, proved: PhoneDigest) -> ChallengeRecord {
    consumed_challenge(
        new_challenge(),
        proved,
        OtpBinding::NewPhone(scope),
        [21; 32],
    )
}

fn session_record() -> SessionRecord {
    SessionRecord {
        id: "019a53a0-0000-7000-8000-000000000043".parse().unwrap(),
        account: account_id(),
        digest: SESSION,
        generation: 4,
        issued_at: NOW - Duration::SECOND,
        expires_at: NOW + Duration::minutes(1),
        revoked_at: None,
    }
}

fn account_record(phone: PhoneDigest) -> AccountRecord {
    AccountRecord {
        id: account_id(),
        phone: PhoneRecord {
            digest: phone,
            encrypted: EncryptedPhone::from_envelope(vec![44; 64]),
        },
        state: AccountState::Active,
        generation: 4,
        phone_version: 1,
        version: 1,
        preferences: Preferences {
            locale: Locale::Fa,
            theme: Theme::System,
        },
    }
}

fn limits(phone_limit: u32, network_limit: u32) -> RatePolicy {
    RatePolicy {
        phone_limit: phone_limit.try_into().unwrap(),
        network_limit: network_limit.try_into().unwrap(),
        window: Duration::minutes(4),
    }
}

struct Harness {
    uow: MockUnitOfWork,
    accounts: MockAccountRepository,
    sessions: MockSessionRepository,
    otps: MockOtpRepository,
    clock: MockClock,
    crypto: MockIdentityCrypto,
    store: StoreId,
}

impl Harness {
    fn new() -> Self {
        Self {
            uow: MockUnitOfWork::new(),
            accounts: MockAccountRepository::new(),
            sessions: MockSessionRepository::new(),
            otps: MockOtpRepository::new(),
            clock: MockClock::new(),
            crypto: MockIdentityCrypto::new(),
            store: StoreId::new(),
        }
    }

    fn change(&self) -> ChangePhone<'_> {
        ChangePhone {
            uow: &self.uow,
            accounts: &self.accounts,
            sessions: &self.sessions,
            otps: &self.otps,
            clock: &self.clock,
            crypto: &self.crypto,
        }
    }

    fn expect_begin(&mut self, seq: &mut Sequence) {
        let store = self.store;
        self.uow
            .expect_begin()
            .once()
            .in_sequence(seq)
            .withf(|mode| *mode == TransactionMode::ReadWrite)
            .returning(move |mode| Ok(TxHandle::new(store, mode, ())));
    }

    /// One authorized resolution: bearer → live session → active account with `phone`.
    fn authorize(&mut self, seq: &mut Sequence, phone: PhoneDigest) {
        self.crypto
            .expect_digest_bearer()
            .once()
            .in_sequence(seq)
            .withf(|token| *token.expose() == [42u8; 32])
            .return_const(Ok(SESSION));
        self.sessions
            .expect_find_session()
            .once()
            .in_sequence(seq)
            .returning(|_, _| Ok(Some(session_record())));
        self.accounts
            .expect_lock_account()
            .once()
            .in_sequence(seq)
            .withf(|_, account| *account == account_id())
            .returning(move |_, _| Ok(Some(account_record(phone))));
        self.clock
            .expect_now()
            .once()
            .in_sequence(seq)
            .return_const(Ok(NOW));
    }

    fn proofs(&mut self, seq: &mut Sequence, old_p: ChangeProof, new_p: ChangeProof) {
        self.otps
            .expect_lock_change_proof()
            .once()
            .in_sequence(seq)
            .withf(|_, id| *id == OLD_PROOF)
            .returning(move |_, _| Ok(Some(old_p)));
        self.otps
            .expect_lock_change_proof()
            .once()
            .in_sequence(seq)
            .withf(|_, id| *id == NEW_PROOF)
            .returning(move |_, _| Ok(Some(new_p)));
    }

    fn no_grant_ports(&mut self) {
        self.sessions.expect_insert_session().never();
        self.sessions.expect_revoke_session().never();
        self.crypto.expect_issue_bearer().never();
        self.crypto.expect_sign_origin().never();
        self.crypto.expect_verify_origin().never();
    }

    fn refused(&mut self) {
        self.accounts.expect_lock_phone().never();
        self.crypto.expect_protect_phone().never();
        self.otps.expect_consume_change_proof().never();
        self.accounts.expect_rebind_phone().never();
        self.uow.expect_commit().never();
        self.uow.expect_rollback().once().return_const(Ok(()));
        self.no_grant_ports();
    }

    async fn run(&self, expected_phone_version: u64, replacement: &str) -> ChangeOutcome {
        let bearer = bearer();
        self.change()
            .execute(ChangeInput {
                bearer: &bearer,
                expected_phone_version,
                old_proof: OLD_PROOF,
                old_challenge: old_challenge(),
                new_proof: NEW_PROOF,
                new_challenge: new_challenge(),
                replacement,
            })
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn change_phone_requires_both_proofs_or_reviewed_case() {
    // Ordinary path: two fresh proofs tied to consumed challenges of one change flow
    // renumber the SAME active account. The service encrypts the replacement itself
    // (record-bound), checks the new-number proof covers exactly that number, consumes
    // both proofs and rebinds before commit. It has no session, origin or id-generator
    // ports at all, so it cannot sign anyone in or merge accounts; the reviewed case is
    // driven separately (T070–T076).
    let mut harness = Harness::new();
    let mut seq = Sequence::new();
    let scope = scope_with(PHONE_CURRENT, FLOW);
    harness.expect_begin(&mut seq);
    harness.authorize(&mut seq, PHONE_CURRENT);
    harness.proofs(
        &mut seq,
        fresh(OLD_PROOF, OtpBinding::OldPhone(scope)),
        fresh(NEW_PROOF, OtpBinding::NewPhone(scope)),
    );
    let old_record = old_challenge_ok(scope);
    let new_record = new_challenge_ok(scope, PHONE_REPLACEMENT);
    harness
        .otps
        .expect_lock_challenge()
        .once()
        .in_sequence(&mut seq)
        .withf(|_, id| *id == old_challenge())
        .returning(move |_, _| Ok(Some(old_record.clone())));
    harness
        .otps
        .expect_lock_challenge()
        .once()
        .in_sequence(&mut seq)
        .withf(|_, id| *id == new_challenge())
        .returning(move |_, _| Ok(Some(new_record.clone())));
    harness
        .crypto
        .expect_lookup_digest()
        .once()
        .in_sequence(&mut seq)
        .withf(|phone| phone.expose() == "+989120009999")
        .return_const(Ok(PHONE_REPLACEMENT));
    harness
        .accounts
        .expect_lock_phone()
        .once()
        .in_sequence(&mut seq)
        .withf(|_, digest| *digest == PHONE_REPLACEMENT)
        .return_const(Ok(None));
    harness
        .crypto
        .expect_protect_phone()
        .once()
        .in_sequence(&mut seq)
        .withf(|account, phone| *account == account_id() && phone.expose() == "+989120009999")
        .return_const(Ok(encrypted_replacement()));
    harness
        .otps
        .expect_consume_change_proof()
        .once()
        .in_sequence(&mut seq)
        .withf(move |_, id, binding, now| {
            *id == OLD_PROOF && *binding == OtpBinding::OldPhone(scope) && *now == NOW
        })
        .returning(|_, _, _, _| Ok(()));
    harness
        .otps
        .expect_consume_change_proof()
        .once()
        .in_sequence(&mut seq)
        .withf(move |_, id, binding, now| {
            *id == NEW_PROOF && *binding == OtpBinding::NewPhone(scope) && *now == NOW
        })
        .returning(|_, _, _, _| Ok(()));
    harness
        .accounts
        .expect_rebind_phone()
        .once()
        .in_sequence(&mut seq)
        .withf(|_, account, expected, record| {
            *account == account_id()
                && *expected == 1
                && record.digest == PHONE_REPLACEMENT
                && record.encrypted == encrypted_replacement()
        })
        .returning(|_, _, _, _| Ok(()));
    harness
        .uow
        .expect_commit()
        .once()
        .return_const(Ok(()))
        .in_sequence(&mut seq);
    harness.no_grant_ports();
    assert_eq!(
        harness.run(1, REPLACEMENT_INPUT).await,
        ChangeOutcome::Changed {
            account: account_id()
        }
    );
}

#[tokio::test]
async fn proof_purpose_binding_or_version_refusals_rebind_nothing() {
    let scope = scope_with(PHONE_CURRENT, FLOW);
    let cases: Vec<(&str, ChangeProof, ChangeProof, u64, ChangeOutcome)> = vec![
        (
            "new proof is a sign-in purpose",
            fresh(OLD_PROOF, OtpBinding::OldPhone(scope)),
            fresh(NEW_PROOF, OtpBinding::SignIn),
            1,
            ChangeOutcome::InvalidProof,
        ),
        (
            "old proof already consumed",
            ChangeProof {
                consumed_at: Some(NOW - Duration::SECOND),
                ..fresh(OLD_PROOF, OtpBinding::OldPhone(scope))
            },
            fresh(NEW_PROOF, OtpBinding::NewPhone(scope)),
            1,
            ChangeOutcome::InvalidProof,
        ),
        (
            "old proof expired",
            proof(OLD_PROOF, OtpBinding::OldPhone(scope), NOW),
            fresh(NEW_PROOF, OtpBinding::NewPhone(scope)),
            1,
            ChangeOutcome::InvalidProof,
        ),
        (
            "proofs bind different flows",
            fresh(OLD_PROOF, OtpBinding::OldPhone(scope)),
            fresh(
                NEW_PROOF,
                OtpBinding::NewPhone(scope_with(PHONE_CURRENT, OperationKey::new([39; 32]))),
            ),
            1,
            ChangeOutcome::InvalidProof,
        ),
        (
            "proofs bind a different account",
            fresh(
                OLD_PROOF,
                OtpBinding::OldPhone(ChangeScope {
                    account: other_id(),
                    ..scope
                }),
            ),
            fresh(
                NEW_PROOF,
                OtpBinding::NewPhone(ChangeScope {
                    account: other_id(),
                    ..scope
                }),
            ),
            1,
            ChangeOutcome::InvalidProof,
        ),
        (
            "expected phone version is stale",
            fresh(OLD_PROOF, OtpBinding::OldPhone(scope)),
            fresh(NEW_PROOF, OtpBinding::NewPhone(scope)),
            0,
            ChangeOutcome::Conflict,
        ),
    ];
    for (name, old_p, new_p, expected_version, refusal) in cases {
        let mut harness = Harness::new();
        let mut seq = Sequence::new();
        harness.expect_begin(&mut seq);
        harness.authorize(&mut seq, PHONE_CURRENT);
        harness.proofs(&mut seq, old_p, new_p);
        harness.otps.expect_lock_challenge().never();
        harness.refused();
        assert_eq!(
            harness.run(expected_version, REPLACEMENT_INPUT).await,
            refusal,
            "refusal expected: {name}"
        );
    }
}

#[tokio::test]
async fn superseded_or_mismatched_challenge_proofs_rebind_nothing() {
    // The old proof's flow binds a number the account no longer carries.
    let stale_scope = scope_with(PHONE_SUPERSEDED, FLOW);
    let mut harness = Harness::new();
    let mut seq = Sequence::new();
    harness.expect_begin(&mut seq);
    harness.authorize(&mut seq, PHONE_CURRENT);
    harness.proofs(
        &mut seq,
        fresh(OLD_PROOF, OtpBinding::OldPhone(stale_scope)),
        fresh(NEW_PROOF, OtpBinding::NewPhone(stale_scope)),
    );
    let old_record = old_challenge_ok(stale_scope);
    harness
        .otps
        .expect_lock_challenge()
        .once()
        .in_sequence(&mut seq)
        .withf(|_, id| *id == old_challenge())
        .returning(move |_, _| Ok(Some(old_record.clone())));
    harness.otps.expect_lock_challenge().never();
    harness.refused();
    assert_eq!(
        harness.run(1, REPLACEMENT_INPUT).await,
        ChangeOutcome::InvalidProof
    );

    // The new proof verified a different number than the one being written.
    let scope = scope_with(PHONE_CURRENT, FLOW);
    let mut harness = Harness::new();
    let mut seq = Sequence::new();
    harness.expect_begin(&mut seq);
    harness.authorize(&mut seq, PHONE_CURRENT);
    harness.proofs(
        &mut seq,
        fresh(OLD_PROOF, OtpBinding::OldPhone(scope)),
        fresh(NEW_PROOF, OtpBinding::NewPhone(scope)),
    );
    let old_record = old_challenge_ok(scope);
    let new_record = new_challenge_ok(scope, PHONE_PROVED_ELSEWHERE);
    harness
        .otps
        .expect_lock_challenge()
        .once()
        .in_sequence(&mut seq)
        .returning(move |_, _| Ok(Some(old_record.clone())));
    harness
        .otps
        .expect_lock_challenge()
        .once()
        .in_sequence(&mut seq)
        .returning(move |_, _| Ok(Some(new_record.clone())));
    harness
        .crypto
        .expect_lookup_digest()
        .once()
        .withf(|phone| phone.expose() == "+989120009999")
        .return_const(Ok(PHONE_REPLACEMENT));
    harness.refused();
    assert_eq!(
        harness.run(1, REPLACEMENT_INPUT).await,
        ChangeOutcome::InvalidProof
    );
}

#[tokio::test]
async fn taken_number_conflicts_without_consuming_proofs() {
    let scope = scope_with(PHONE_CURRENT, FLOW);
    let mut harness = Harness::new();
    let mut seq = Sequence::new();
    harness.expect_begin(&mut seq);
    harness.authorize(&mut seq, PHONE_CURRENT);
    harness.proofs(
        &mut seq,
        fresh(OLD_PROOF, OtpBinding::OldPhone(scope)),
        fresh(NEW_PROOF, OtpBinding::NewPhone(scope)),
    );
    let old_record = old_challenge_ok(scope);
    let new_record = new_challenge_ok(scope, PHONE_REPLACEMENT);
    harness
        .otps
        .expect_lock_challenge()
        .once()
        .in_sequence(&mut seq)
        .withf(|_, id| *id == old_challenge())
        .returning(move |_, _| Ok(Some(old_record.clone())));
    harness
        .otps
        .expect_lock_challenge()
        .once()
        .in_sequence(&mut seq)
        .withf(|_, id| *id == new_challenge())
        .returning(move |_, _| Ok(Some(new_record.clone())));
    harness
        .crypto
        .expect_lookup_digest()
        .once()
        .return_const(Ok(PHONE_REPLACEMENT));
    let holder = AccountRecord {
        id: other_id(),
        ..account_record(PHONE_REPLACEMENT)
    };
    harness
        .accounts
        .expect_lock_phone()
        .once()
        .in_sequence(&mut seq)
        .withf(|_, digest| *digest == PHONE_REPLACEMENT)
        .returning(move |_, _| Ok(Some(holder.clone())));
    harness.crypto.expect_protect_phone().never();
    harness.otps.expect_consume_change_proof().never();
    harness.accounts.expect_rebind_phone().never();
    harness.uow.expect_commit().never();
    harness.uow.expect_rollback().once().return_const(Ok(()));
    harness.no_grant_ports();
    assert_eq!(
        harness.run(1, REPLACEMENT_INPUT).await,
        ChangeOutcome::Conflict
    );
}

#[tokio::test]
async fn unauthorised_bearer_cannot_start_a_change() {
    let mut harness = Harness::new();
    let mut seq = Sequence::new();
    harness.expect_begin(&mut seq);
    harness
        .crypto
        .expect_digest_bearer()
        .once()
        .in_sequence(&mut seq)
        .return_const(Ok(SESSION));
    harness
        .sessions
        .expect_find_session()
        .once()
        .in_sequence(&mut seq)
        .return_const(Ok(None));
    harness.accounts.expect_lock_account().never();
    harness.clock.expect_now().never();
    harness.otps.expect_lock_change_proof().never();
    harness.refused();
    assert_eq!(
        harness.run(1, REPLACEMENT_INPUT).await,
        ChangeOutcome::InvalidProof
    );
}

#[tokio::test]
async fn change_issuance_uses_explicit_binding_without_account_lookup() {
    // Purpose-aware issuance (deferred from T066, first driven here): a change challenge is
    // issued from an explicit binding and never resolves or locks an account by phone — a
    // replacement claimant need not possess the lost number to receive the new-number proof.
    let mut mocks = Issuance::new();
    let scope = scope_with(PHONE_CURRENT, FLOW);
    let challenge = issuance_challenge();
    mocks.pre_txn();

    let mut seq = Sequence::new();
    mocks.expect_tx1(&mut seq, scope, challenge);
    mocks.expect_tx2(&mut seq, challenge);
    mocks.otps.expect_dispatch_state().never();

    let request = RequestOtp {
        uow: &mocks.uow,
        accounts: &mocks.accounts,
        otps: &mocks.otps,
        rates: &mocks.rates,
        clock: &mocks.clock,
        ids: &mocks.ids,
        crypto: &mocks.crypto,
        analytics: &mocks.analytics,
        primary: &mocks.sms,
        secondary: &mocks.sms,
        policy: OtpPolicy::new(
            Duration::minutes(2),
            Duration::SECOND,
            4.try_into().unwrap(),
            limits(8, 8),
            limits(8, 8),
        )
        .unwrap(),
    };
    let result = request
        .execute_change(ChangeSendRequest {
            phone: PHONE_INPUT,
            browser: BROWSER,
            operation: SEND_OP,
            network: IpAddr::V4(Ipv4Addr::LOCALHOST),
            binding: OtpBinding::OldPhone(scope),
        })
        .await
        .unwrap();
    assert_eq!(
        result,
        SendResult::Challenge {
            id: challenge,
            expires_at: NOW + Duration::minutes(2),
            resend_at: NOW + Duration::SECOND,
            step: SendStep::EnterCode,
        }
    );
}

/// All mock collaborators purpose-aware issuance may touch, bundled so each wiring
/// helper stays within the argument limit without changing any expectation.
struct Issuance {
    uow: MockUnitOfWork,
    accounts: MockAccountRepository,
    otps: MockOtpRepository,
    rates: MockRateLimiter,
    clock: MockClock,
    ids: MockIdGenerator,
    crypto: MockIdentityCrypto,
    analytics: MockAnalyticsRepository,
    sms: MockSmsSender,
    store: StoreId,
}

impl Issuance {
    fn new() -> Self {
        Self {
            uow: MockUnitOfWork::new(),
            accounts: MockAccountRepository::new(),
            otps: MockOtpRepository::new(),
            rates: MockRateLimiter::new(),
            clock: MockClock::new(),
            ids: MockIdGenerator::new(),
            crypto: MockIdentityCrypto::new(),
            analytics: MockAnalyticsRepository::new(),
            sms: MockSmsSender::new(),
            store: StoreId::new(),
        }
    }

    /// Pre-transaction key derivation plus the ports change issuance must never touch.
    fn pre_txn(&mut self) {
        self.crypto
            .expect_lookup_digest()
            .once()
            .withf(|phone| phone.expose() == "+989120001234")
            .return_const(Ok(PHONE_CURRENT));
        self.crypto
            .expect_phone_rate_key()
            .once()
            .return_const(Ok(PHONE_RATE));
        self.crypto
            .expect_network_rate_key()
            .once()
            .withf(|ip| *ip == IpAddr::V4(Ipv4Addr::LOCALHOST))
            .return_const(Ok(NETWORK_RATE));
        self.accounts.expect_lock_phone().never();
        self.accounts.expect_resolve_verified_phone().never();
        self.accounts.expect_rebind_phone().never();
        self.accounts.expect_lock_account().never();
        self.crypto.expect_issue_bearer().never();
        self.otps.expect_lock_change_proof().never();
    }

    /// Transaction one: inspect → admit (charge, ids, code, digest, issue) → reserve,
    /// then commit before any provider call.
    fn expect_tx1(&mut self, seq: &mut Sequence, scope: ChangeScope, challenge: UserChallengeId) {
        let store = self.store;
        self.uow
            .expect_begin()
            .once()
            .in_sequence(seq)
            .withf(|mode| *mode == TransactionMode::ReadWrite)
            .returning(move |mode| Ok(TxHandle::new(store, mode, ())));
        self.clock
            .expect_now()
            .once()
            .in_sequence(seq)
            .return_const(Ok(NOW));
        self.otps
            .expect_inspect_send()
            .once()
            .in_sequence(seq)
            .withf(move |_, operation, phone, browser, binding| {
                *operation == SEND_OP
                    && *phone == PHONE_CURRENT
                    && *browser == BROWSER
                    && *binding == OtpBinding::OldPhone(scope)
            })
            .return_const(Ok(SendInspection::New { resend_at: None }));
        self.rates
            .expect_charge_pair()
            .once()
            .in_sequence(seq)
            .withf(|_, charge| {
                charge.purpose == RatePurpose::Send
                    && charge.subject == PHONE_CURRENT
                    && charge.phone == PHONE_RATE
                    && charge.network == NETWORK_RATE
                    && charge.now == NOW
            })
            .return_const(Ok(RateDecision::Allowed));
        self.ids
            .expect_next_user_challenge_id()
            .once()
            .in_sequence(seq)
            .returning(move || Ok(challenge));
        self.crypto
            .expect_issue_otp()
            .once()
            .in_sequence(seq)
            .returning(|| Ok(OtpCode::parse(CODE).unwrap()));
        self.crypto
            .expect_digest_otp()
            .once()
            .in_sequence(seq)
            .withf(move |id, binding, code| {
                *id == challenge
                    && *binding == OtpBinding::OldPhone(scope)
                    && *code.expose() == *b"012345"
            })
            .return_const(Ok(OtpDigest::new([8; 32])));
        self.otps
            .expect_issue_challenge()
            .once()
            .in_sequence(seq)
            .withf(move |_, record, at| {
                record.id == challenge
                    && record.binding == OtpBinding::OldPhone(scope)
                    && record.state == ChallengeState::Pending
                    && record.operation == SEND_OP
                    && record.browser == BROWSER
                    && record.phone == PHONE_CURRENT
                    && *at == NOW
            })
            .returning(|_, record, _| Ok(record.clone()));
        self.otps
            .expect_reserve_dispatch()
            .once()
            .in_sequence(seq)
            .withf(move |_, id, slot, at| {
                *id == challenge && *slot == ProviderSlot::Primary && *at == NOW
            })
            .return_const(Ok(true));
        self.uow
            .expect_commit()
            .once()
            .return_const(Ok(()))
            .in_sequence(seq);
    }

    /// Dispatch recording after the accepted primary send, in its own committed
    /// transaction.
    fn expect_tx2(&mut self, seq: &mut Sequence, challenge: UserChallengeId) {
        let store = self.store;
        self.sms
            .expect_send_otp()
            .once()
            .in_sequence(seq)
            .withf(move |message| {
                message.challenge == challenge
                    && *message.code.expose() == *b"012345"
                    && message.recipient.expose() == "+989120001234"
                    && message.expires_at == NOW + Duration::minutes(2)
            })
            .return_const(SubmissionOutcome::Accepted);
        self.uow
            .expect_begin()
            .once()
            .in_sequence(seq)
            .withf(|mode| *mode == TransactionMode::ReadWrite)
            .returning(move |mode| Ok(TxHandle::new(store, mode, ())));
        self.otps
            .expect_record_dispatch()
            .once()
            .in_sequence(seq)
            .withf(move |_, id, slot, outcome| {
                *id == challenge
                    && *slot == ProviderSlot::Primary
                    && *outcome == SubmissionOutcome::Accepted
            })
            .returning(|_, _, _, _| Ok(()));
        self.clock
            .expect_now()
            .once()
            .in_sequence(seq)
            .return_const(Ok(NOW));
        // The classified acceptance is a committed §13 fact of this same transaction.
        self.analytics
            .expect_record()
            .once()
            .in_sequence(seq)
            .withf(|_, key, at, event| {
                *key == derive_event_key(&SEND_OP, DISPATCH_PRIMARY)
                    && *at == NOW
                    && *event
                        == AnalyticsEvent::AuthCodeSent {
                            provider: ProviderSlot::Primary,
                        }
            })
            .returning(|_, _, _, _| Ok(()));
        self.uow
            .expect_commit()
            .once()
            .return_const(Ok(()))
            .in_sequence(seq);
    }
}
