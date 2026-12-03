//! In-crate mirror of the T073 direct-mock assisted-rebind driver, kept for the package
//! coverage floor (`check-quality-gates.py coverage`). The authoritative witness remains
//! `crates/testkit/tests/mock_assisted_change.rs`; this copy exercises the same
//! `identity::application` code through the same public ports so that `-p identity`
//! measurement sees the assisted rebind paths.
use identity::{
    application::change_phone::{AssistedChange, AssistedInput, ChangeOutcome},
    ports::{
        AccountRecord, AccountState, BindingDigest, ChallengeRecord, ChallengeState, ChangeProof,
        ChangeProofId, ChangeScope, EncryptedPhone, IdentityAuditEvent, MockAccountRepository,
        MockIdentityAuditRepository, MockIdentityCrypto, MockOtpRepository, OperationKey,
        OtpBinding, OtpDigest, PhoneDigest, PhoneRecord, Preferences, ReviewReason,
        ReviewedApproval, ReviewedApprovalId,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{AccountId, AdminId, UserChallengeId},
    locale::{Locale, Theme},
    ports::{
        clock::MockClock,
        unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
    },
};
use mockall::Sequence;
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const CASE: OperationKey = OperationKey::new([61; 32]);
const CASE_OTHER: OperationKey = OperationKey::new([64; 32]);
const FLOW: OperationKey = OperationKey::new([30; 32]);
const PROOF: ChangeProofId = ChangeProofId::new([62; 32]);
const APPROVAL: ReviewedApprovalId = ReviewedApprovalId::new([62; 32]);
const BROWSER: BindingDigest = BindingDigest::new([1; 32]);
const PHONE_CURRENT: PhoneDigest = PhoneDigest::new([43; 32]);
const PHONE_REPL: PhoneDigest = PhoneDigest::new([22; 32]);
const PHONE_ELSEWHERE: PhoneDigest = PhoneDigest::new([25; 32]);
const PROOF_OP: OperationKey = OperationKey::new([63; 32]);
const REPLACEMENT_INPUT: &str = "09120009999";

fn admin_id() -> AdminId {
    "019a53a0-0000-7000-8000-000000000061".parse().unwrap()
}

fn account_id() -> AccountId {
    "019a53a0-0000-7000-8000-000000000041".parse().unwrap()
}

fn taken_by() -> AccountId {
    "019a53a0-0000-7000-8000-000000000042".parse().unwrap()
}

fn challenge_id() -> UserChallengeId {
    "019a53a0-0000-7000-8000-000000000063".parse().unwrap()
}

fn scope() -> ChangeScope {
    ChangeScope {
        account: account_id(),
        phone_version: 1,
        phone: PHONE_REPL,
        flow: FLOW,
    }
}

fn reviewed_binding(case: OperationKey) -> OtpBinding {
    OtpBinding::ReviewedReplacement {
        case,
        scope: scope(),
    }
}

fn stored_approval(consumed: bool, expires_at: OffsetDateTime) -> ReviewedApproval {
    ReviewedApproval {
        id: APPROVAL,
        case: CASE,
        reason: ReviewReason::LostNumber,
        actor: admin_id(),
        proof: PROOF,
        scope: scope(),
        expires_at,
        consumed_at: consumed.then_some(NOW - Duration::SECOND),
    }
}

fn live_proof(binding: OtpBinding, expires_at: OffsetDateTime) -> ChangeProof {
    ChangeProof {
        id: PROOF,
        binding,
        expires_at,
        consumed_at: None,
    }
}

fn spent_challenge(phone: PhoneDigest) -> ChallengeRecord {
    ChallengeRecord {
        id: challenge_id(),
        phone,
        browser: BROWSER,
        binding: reviewed_binding(CASE),
        digest: OtpDigest::new(*PROOF.as_bytes()),
        expires_at: NOW + Duration::minutes(2),
        resend_at: NOW + Duration::SECOND,
        attempts_left: 3,
        state: ChallengeState::Consumed,
        operation: PROOF_OP,
    }
}

fn account() -> AccountRecord {
    AccountRecord {
        id: account_id(),
        phone: PhoneRecord {
            digest: PHONE_CURRENT,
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

fn encrypted() -> EncryptedPhone {
    EncryptedPhone::from_envelope(vec![23; 64])
}

struct Harness {
    uow: MockUnitOfWork,
    accounts: MockAccountRepository,
    otps: MockOtpRepository,
    crypto: MockIdentityCrypto,
    audit: MockIdentityAuditRepository,
    clock: MockClock,
    store: StoreId,
}

impl Harness {
    fn new() -> Self {
        Self {
            uow: MockUnitOfWork::new(),
            accounts: MockAccountRepository::new(),
            otps: MockOtpRepository::new(),
            crypto: MockIdentityCrypto::new(),
            audit: MockIdentityAuditRepository::new(),
            clock: MockClock::new(),
            store: StoreId::new(),
        }
    }

    fn service(&self) -> AssistedChange<'_> {
        AssistedChange {
            uow: &self.uow,
            accounts: &self.accounts,
            otps: &self.otps,
            crypto: &self.crypto,
            audit: &self.audit,
            clock: &self.clock,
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

    fn expect_clock_now(&mut self, seq: &mut Sequence) {
        self.clock
            .expect_now()
            .once()
            .in_sequence(seq)
            .return_const(Ok(NOW));
    }

    fn expect_approval(&mut self, seq: &mut Sequence, found: Option<ReviewedApproval>) {
        self.accounts
            .expect_lock_approval()
            .once()
            .in_sequence(seq)
            .withf(|_, id| *id == APPROVAL)
            .returning(move |_, _| Ok(found));
    }

    fn expect_account(&mut self, seq: &mut Sequence) {
        self.accounts
            .expect_lock_account()
            .once()
            .in_sequence(seq)
            .withf(|_, id| *id == account_id())
            .returning(|_, _| Ok(Some(account())));
    }

    fn expect_proof(&mut self, seq: &mut Sequence, proof: Option<ChangeProof>) {
        self.otps
            .expect_lock_change_proof()
            .once()
            .in_sequence(seq)
            .withf(|_, id| *id == PROOF)
            .returning(move |_, _| Ok(proof));
    }

    fn expect_challenge(&mut self, seq: &mut Sequence, record: Option<ChallengeRecord>) {
        self.otps
            .expect_lock_challenge()
            .once()
            .in_sequence(seq)
            .withf(|_, id| *id == challenge_id())
            .returning(move |_, _| Ok(record.clone()));
    }

    fn expect_lookup(&mut self, seq: &mut Sequence, digest: PhoneDigest) {
        self.crypto
            .expect_lookup_digest()
            .once()
            .in_sequence(seq)
            .withf(|phone| phone.expose() == "+989120009999")
            .return_const(Ok(digest));
    }

    fn expect_free_replacement(&mut self, seq: &mut Sequence) {
        self.accounts
            .expect_lock_phone()
            .once()
            .in_sequence(seq)
            .withf(|_, digest| *digest == PHONE_REPL)
            .return_const(Ok(None));
    }

    fn expect_protect(&mut self, seq: &mut Sequence) {
        self.crypto
            .expect_protect_phone()
            .once()
            .in_sequence(seq)
            .withf(|account, phone| *account == account_id() && phone.expose() == "+989120009999")
            .return_const(Ok(encrypted()));
    }

    fn expect_spends_and_rebind(&mut self, seq: &mut Sequence) {
        self.accounts
            .expect_consume_approval()
            .once()
            .in_sequence(seq)
            .withf(|_, id, at| *id == APPROVAL && *at == NOW)
            .returning(|_, _, _| Ok(()));
        self.otps
            .expect_consume_change_proof()
            .once()
            .in_sequence(seq)
            .withf(move |_, id, binding, at| {
                *id == PROOF && *binding == reviewed_binding(CASE) && *at == NOW
            })
            .returning(|_, _, _, _| Ok(()));
        self.accounts
            .expect_rebind_phone()
            .once()
            .in_sequence(seq)
            .withf(|_, id, expected, record| {
                *id == account_id()
                    && *expected == 1
                    && record.digest == PHONE_REPL
                    && record.encrypted == encrypted()
            })
            .returning(|_, _, _, _| Ok(()));
    }

    /// Registers the happy wiring through the challenge and number gates, then fails the
    /// attributed audit append; nothing after the failure may commit.
    fn expect_audit_failure(&mut self, seq: &mut Sequence) {
        self.audit
            .expect_append()
            .once()
            .in_sequence(seq)
            .withf(|_, key, event| {
                *key == OperationKey::new(*APPROVAL.as_bytes())
                    && *event
                        == IdentityAuditEvent::AssistedPhoneChange {
                            actor: admin_id(),
                            case: CASE,
                            reason: ReviewReason::LostNumber,
                            occurred_at: NOW,
                        }
            })
            .return_const(Err(DomainError::validation(ErrorCode::InvalidValue)));
        self.uow.expect_commit().never();
        self.uow.expect_rollback().once().return_const(Ok(()));
    }

    fn expect_commit(&mut self, seq: &mut Sequence) {
        self.audit
            .expect_append()
            .once()
            .in_sequence(seq)
            .withf(|_, key, event| {
                *key == OperationKey::new(*APPROVAL.as_bytes())
                    && *event
                        == IdentityAuditEvent::AssistedPhoneChange {
                            actor: admin_id(),
                            case: CASE,
                            reason: ReviewReason::LostNumber,
                            occurred_at: NOW,
                        }
            })
            .returning(|_, _, _| Ok(()));
        self.uow
            .expect_commit()
            .once()
            .in_sequence(seq)
            .return_const(Ok(()));
        self.uow.expect_rollback().never();
    }

    fn expect_no_spends(&mut self) {
        self.accounts.expect_consume_approval().never();
        self.otps.expect_consume_change_proof().never();
        self.accounts.expect_rebind_phone().never();
        self.accounts.expect_lock_phone().never();
        self.crypto.expect_protect_phone().never();
        self.audit.expect_append().never();
        self.uow.expect_commit().never();
        self.uow.expect_rollback().once().return_const(Ok(()));
    }

    async fn run(&self, expected_phone_version: u64) -> Result<ChangeOutcome, DomainError> {
        self.service()
            .execute(AssistedInput {
                approval: APPROVAL,
                proof: PROOF,
                proof_challenge: challenge_id(),
                expected_phone_version,
                replacement: REPLACEMENT_INPUT,
            })
            .await
    }

    /// Wiring shared by every case that reaches proof evaluation.
    fn approve_account_and(&mut self, seq: &mut Sequence) {
        self.expect_approval(
            seq,
            Some(stored_approval(false, NOW + Duration::minutes(5))),
        );
        self.expect_clock_now(seq);
        self.expect_account(seq);
    }

    fn approve_account_proof_challenge(
        &mut self,
        seq: &mut Sequence,
        challenge: Option<ChallengeRecord>,
    ) {
        self.approve_account_and(seq);
        self.expect_proof(
            seq,
            Some(live_proof(
                reviewed_binding(CASE),
                NOW + Duration::minutes(5),
            )),
        );
        self.expect_challenge(seq, challenge);
    }
}

#[tokio::test]
async fn assisted_rebind_consumes_both_spends_and_appends_attributed_audit() {
    // Audit attributed to the APPROVING actor stored in the approval, keyed once per
    // approval, carrying only digest-level material.
    let mut harness = Harness::new();
    let mut seq = Sequence::new();
    harness.expect_begin(&mut seq);
    harness.approve_account_proof_challenge(&mut seq, Some(spent_challenge(PHONE_REPL)));
    harness.expect_lookup(&mut seq, PHONE_REPL);
    harness.expect_free_replacement(&mut seq);
    harness.expect_protect(&mut seq);
    harness.expect_spends_and_rebind(&mut seq);
    harness.expect_commit(&mut seq);
    assert_eq!(
        harness.run(1).await,
        Ok(ChangeOutcome::Changed {
            account: account_id()
        })
    );
}

#[tokio::test]
async fn assisted_missing_or_spent_or_expired_approval_refuses() {
    for (name, found) in [
        ("missing", None),
        (
            "consumed",
            Some(stored_approval(true, NOW + Duration::minutes(5))),
        ),
        ("expired", Some(stored_approval(false, NOW))),
    ] {
        let mut harness = Harness::new();
        let mut seq = Sequence::new();
        harness.expect_begin(&mut seq);
        harness.expect_approval(&mut seq, found);
        if name != "missing" {
            harness.expect_clock_now(&mut seq);
        }
        harness.expect_no_spends();
        assert_eq!(
            harness.run(1).await,
            Ok(ChangeOutcome::InvalidProof),
            "approval must refuse: {name}"
        );
    }
}

#[tokio::test]
async fn assisted_stale_expected_version_conflicts_without_spends() {
    let mut harness = Harness::new();
    let mut seq = Sequence::new();
    harness.expect_begin(&mut seq);
    harness.approve_account_and(&mut seq);
    harness.expect_no_spends();
    assert_eq!(harness.run(0).await, Ok(ChangeOutcome::Conflict));
}

#[tokio::test]
async fn assisted_wrong_purpose_case_or_expired_proof_refuses() {
    for (name, proof) in [
        (
            "wrong purpose",
            Some(live_proof(
                OtpBinding::OldPhone(scope()),
                NOW + Duration::minutes(5),
            )),
        ),
        (
            "case mismatch",
            Some(live_proof(
                reviewed_binding(CASE_OTHER),
                NOW + Duration::minutes(5),
            )),
        ),
        (
            "expired proof",
            Some(live_proof(reviewed_binding(CASE), NOW)),
        ),
    ] {
        let mut harness = Harness::new();
        let mut seq = Sequence::new();
        harness.expect_begin(&mut seq);
        harness.approve_account_and(&mut seq);
        harness.expect_proof(&mut seq, proof);
        harness.expect_no_spends();
        assert_eq!(
            harness.run(1).await,
            Ok(ChangeOutcome::InvalidProof),
            "proof must refuse: {name}"
        );
    }
}

#[tokio::test]
async fn assisted_challenge_tie_failures_refuse() {
    for (name, challenge) in [
        ("missing", None),
        (
            "proved other number",
            Some(spent_challenge(PHONE_ELSEWHERE)),
        ),
    ] {
        let mut harness = Harness::new();
        let mut seq = Sequence::new();
        harness.expect_begin(&mut seq);
        harness.approve_account_proof_challenge(&mut seq, challenge);
        harness.expect_no_spends();
        assert_eq!(
            harness.run(1).await,
            Ok(ChangeOutcome::InvalidProof),
            "challenge must refuse: {name}"
        );
    }
}

#[tokio::test]
async fn assisted_number_in_use_conflicts_without_consuming() {
    let mut harness = Harness::new();
    let mut seq = Sequence::new();
    harness.expect_begin(&mut seq);
    harness.approve_account_proof_challenge(&mut seq, Some(spent_challenge(PHONE_REPL)));
    harness.expect_lookup(&mut seq, PHONE_REPL);
    let holder = AccountRecord {
        id: taken_by(),
        ..account()
    };
    harness
        .accounts
        .expect_lock_phone()
        .once()
        .in_sequence(&mut seq)
        .withf(|_, digest| *digest == PHONE_REPL)
        .returning(move |_, _| Ok(Some(holder.clone())));
    harness.expect_no_spends();
    assert_eq!(harness.run(1).await, Ok(ChangeOutcome::Conflict));
}

#[tokio::test]
async fn audit_failure_rolls_back_rebind_and_both_consumptions() {
    let mut harness = Harness::new();
    let mut seq = Sequence::new();
    harness.expect_begin(&mut seq);
    harness.approve_account_proof_challenge(&mut seq, Some(spent_challenge(PHONE_REPL)));
    harness.expect_lookup(&mut seq, PHONE_REPL);
    harness.expect_free_replacement(&mut seq);
    harness.expect_protect(&mut seq);
    // Both spends and the rebind run inside the same transaction; the audit append fails
    // afterwards, so nothing commits and the original number plus both unused records stand
    // (rolled back with the transaction; observed statefully in T074/T075).
    harness.expect_spends_and_rebind(&mut seq);
    harness.expect_audit_failure(&mut seq);
    assert!(harness.run(1).await.is_err());
}
