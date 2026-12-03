//! T070: direct-mock driver for the reviewed lost-number APPROVAL action.
//! The service module `identity::application::approve_lost_number` does not exist until
//! T072, so this driver is a registered intended compile-only RED.
//!
//! Actor authority comes only from the verified second-factor Console session, re-read at
//! mutation time (posted actors are structurally impossible: the input has no `AdminId`
//! field). End-user authority is structurally impossible too — the service holds no
//! identity session, origin or id-generator ports at all, and approval can never rebind
//! (`rebind_phone` forbidden on every path).
use admin::{
    domain::{
        admin_state::{AdminState, Eligibility, SecurityEpoch},
        audit::Factor,
        auth_state::BindingDigest as ConsoleBinding,
        session_state::{SessionInput, SessionState},
    },
    ports::{admin_repository::MockAdminRepository, session_store::MockSessionStore},
};
use identity::{
    application::approve_lost_number::{ApprovalInput, ApprovalOutcome, ApproveLostNumber},
    ports::{
        AccountRecord, AccountState, ChallengeRecord, ChallengeState, ChangeProof, ChangeProofId,
        ChangeScope, EncryptedPhone, MockAccountRepository, MockIdentityCrypto, MockOtpRepository,
        OperationKey, OtpBinding, PhoneDigest, PhoneRecord, ReviewReason, ReviewedApprovalId,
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
const LIFETIME: Duration = Duration::hours(24);
const ACTOR: ConsoleBinding = ConsoleBinding::new([60; 32]);
const CASE: OperationKey = OperationKey::new([61; 32]);
const FLOW: OperationKey = OperationKey::new([30; 32]);
const PROOF: ChangeProofId = ChangeProofId::new([62; 32]);
const APPROVAL: ReviewedApprovalId = ReviewedApprovalId::new(*PROOF.as_bytes());
const PHONE_CURRENT: PhoneDigest = PhoneDigest::new([43; 32]);
const PHONE_REPLACEMENT: PhoneDigest = PhoneDigest::new([22; 32]);
const REPLACEMENT_INPUT: &str = "09120009999";

fn admin_id() -> AdminId {
    "019a53a0-0000-7000-8000-000000000061".parse().unwrap()
}

fn account_id() -> AccountId {
    "019a53a0-0000-7000-8000-000000000041".parse().unwrap()
}

fn proof_challenge() -> UserChallengeId {
    "019a53a0-0000-7000-8000-000000000064".parse().unwrap()
}

/// The reviewed case scope binds the account, its CURRENT phone version as the freshness
/// fence and the replacement number's digest (the claimant proved that new number).
fn scope() -> ChangeScope {
    ChangeScope {
        account: account_id(),
        phone_version: 1,
        phone: PHONE_REPLACEMENT,
        flow: FLOW,
    }
}

fn binding() -> OtpBinding {
    OtpBinding::ReviewedReplacement {
        case: CASE,
        scope: scope(),
    }
}

fn session(complete: bool, epoch: u64) -> SessionState {
    SessionState::try_from(SessionInput {
        id: "019a53a0-0000-7000-8000-000000000063".parse().unwrap(),
        admin_id: admin_id(),
        epoch: SecurityEpoch::new(epoch),
        primary_verified: true,
        factor: complete.then_some(Factor::Passkey),
        issued_at: NOW - Duration::SECOND,
        expires_at: NOW + Duration::minutes(5),
        idle_timeout: Duration::minutes(5),
    })
    .unwrap()
}

fn active_admin(epoch: u64) -> AdminState {
    AdminState::new(admin_id(), Eligibility::Active, SecurityEpoch::new(epoch))
}

fn account_record() -> AccountRecord {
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
        preferences: identity::ports::Preferences {
            locale: Locale::Fa,
            theme: Theme::System,
        },
    }
}

fn live_proof() -> ChangeProof {
    ChangeProof {
        id: PROOF,
        binding: binding(),
        expires_at: NOW + Duration::minutes(5),
        consumed_at: None,
    }
}

fn spent_challenge() -> ChallengeRecord {
    ChallengeRecord {
        id: proof_challenge(),
        phone: PHONE_REPLACEMENT,
        browser: identity::ports::BindingDigest::new([1; 32]),
        binding: binding(),
        digest: identity::ports::OtpDigest::new(*PROOF.as_bytes()),
        expires_at: NOW + Duration::minutes(2),
        resend_at: NOW + Duration::SECOND,
        attempts_left: 3,
        state: ChallengeState::Consumed,
        operation: OperationKey::new([65; 32]),
    }
}

struct Harness {
    uow: MockUnitOfWork,
    sessions: MockSessionStore,
    admins: MockAdminRepository,
    accounts: MockAccountRepository,
    otps: MockOtpRepository,
    clock: MockClock,
    crypto: MockIdentityCrypto,
    store: StoreId,
}

impl Harness {
    fn new() -> Self {
        Self {
            uow: MockUnitOfWork::new(),
            sessions: MockSessionStore::new(),
            admins: MockAdminRepository::new(),
            accounts: MockAccountRepository::new(),
            otps: MockOtpRepository::new(),
            clock: MockClock::new(),
            crypto: MockIdentityCrypto::new(),
            store: StoreId::new(),
        }
    }

    fn service(&self) -> ApproveLostNumber<'_> {
        ApproveLostNumber {
            uow: &self.uow,
            sessions: &self.sessions,
            admins: &self.admins,
            accounts: &self.accounts,
            otps: &self.otps,
            crypto: &self.crypto,
            clock: &self.clock,
            approval_lifetime: LIFETIME,
        }
    }

    fn input(reason: Option<ReviewReason>) -> ApprovalInput<'static> {
        ApprovalInput {
            actor: ACTOR,
            case: CASE,
            reason,
            account: account_id(),
            expected_phone_version: 1,
            replacement: REPLACEMENT_INPUT,
            proof: PROOF,
            proof_challenge: proof_challenge(),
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

    fn forbid_grants(&mut self) {
        self.accounts.expect_rebind_phone().never();
        self.accounts.expect_consume_approval().never();
        self.otps.expect_consume_change_proof().never();
        self.crypto.expect_issue_bearer().never();
    }
}

#[tokio::test]
async fn approve_lost_number_persists_one_bound_single_use_approval() {
    let mut harness = Harness::new();
    let mut seq = Sequence::new();
    harness.expect_begin(&mut seq);
    harness
        .clock
        .expect_now()
        .once()
        .in_sequence(&mut seq)
        .return_const(Ok(NOW));
    harness
        .sessions
        .expect_check_current()
        .once()
        .in_sequence(&mut seq)
        .withf(|_, actor, now| *actor == ACTOR && *now == NOW)
        .returning(|_, _, _| Ok(session(true, 0)));
    harness
        .admins
        .expect_lock()
        .once()
        .in_sequence(&mut seq)
        .withf(|_, ids| ids == &[admin_id()])
        .returning(|_, _| Ok(vec![active_admin(0)]));
    harness
        .accounts
        .expect_lock_account()
        .once()
        .in_sequence(&mut seq)
        .withf(|_, account| *account == account_id())
        .return_const(Ok(Some(account_record())));
    harness
        .otps
        .expect_lock_change_proof()
        .once()
        .in_sequence(&mut seq)
        .withf(|_, id| *id == PROOF)
        .return_const(Ok(Some(live_proof())));
    harness
        .otps
        .expect_lock_challenge()
        .once()
        .in_sequence(&mut seq)
        .withf(|_, id| *id == proof_challenge())
        .return_const(Ok(Some(spent_challenge())));
    harness
        .crypto
        .expect_lookup_digest()
        .once()
        .in_sequence(&mut seq)
        .withf(|phone| phone.expose() == "+989120009999")
        .return_const(Ok(PHONE_REPLACEMENT));
    harness
        .accounts
        .expect_put_approval()
        .once()
        .in_sequence(&mut seq)
        .withf(|_, approval| {
            approval.id == APPROVAL
                && approval.case == CASE
                && approval.reason == ReviewReason::LostNumber
                && approval.actor == admin_id()
                && approval.proof == PROOF
                && approval.scope == scope()
                && approval.expires_at == NOW + Duration::minutes(5)
                && approval.consumed_at.is_none()
        })
        .returning(|_, _| Ok(()));
    harness
        .uow
        .expect_commit()
        .once()
        .in_sequence(&mut seq)
        .return_const(Ok(()));
    harness.forbid_grants();
    let outcome = harness
        .service()
        .execute(Harness::input(Some(ReviewReason::LostNumber)))
        .await
        .unwrap();
    assert_eq!(outcome, ApprovalOutcome::Approved { approval: APPROVAL });
}

#[tokio::test]
async fn staff_without_completed_second_factor_cannot_approve() {
    // (a) The session store refuses at mutation time: primary verified but the second
    // factor is not complete for this session.
    let mut harness = Harness::new();
    let mut seq = Sequence::new();
    harness.expect_begin(&mut seq);
    harness
        .clock
        .expect_now()
        .once()
        .in_sequence(&mut seq)
        .return_const(Ok(NOW));
    harness
        .sessions
        .expect_check_current()
        .once()
        .in_sequence(&mut seq)
        .withf(|_, actor, _| *actor == ACTOR)
        .return_const(Err(DomainError::forbidden(ErrorCode::PermissionDenied)));
    harness.admins.expect_lock().never();
    harness.accounts.expect_lock_account().never();
    harness.accounts.expect_put_approval().never();
    harness.uow.expect_commit().never();
    harness
        .uow
        .expect_rollback()
        .once()
        .in_sequence(&mut seq)
        .return_const(Ok(()));
    assert_eq!(
        harness
            .service()
            .execute(Harness::input(Some(ReviewReason::LostNumber)))
            .await,
        Ok(ApprovalOutcome::Refused)
    );

    // (b) Authority changed between the read-only review and the click: the session is
    // live but the locked admin carries a newer security epoch, so check_access fails.
    let mut harness = Harness::new();
    let mut seq = Sequence::new();
    harness.expect_begin(&mut seq);
    harness
        .clock
        .expect_now()
        .once()
        .in_sequence(&mut seq)
        .return_const(Ok(NOW));
    harness
        .sessions
        .expect_check_current()
        .once()
        .in_sequence(&mut seq)
        .returning(|_, _, _| Ok(session(true, 0)));
    harness
        .admins
        .expect_lock()
        .once()
        .in_sequence(&mut seq)
        .returning(|_, _| Ok(vec![active_admin(9)]));
    harness.accounts.expect_put_approval().never();
    harness.uow.expect_commit().never();
    harness
        .uow
        .expect_rollback()
        .once()
        .in_sequence(&mut seq)
        .return_const(Ok(()));
    assert_eq!(
        harness
            .service()
            .execute(Harness::input(Some(ReviewReason::LostNumber)))
            .await,
        Ok(ApprovalOutcome::Refused)
    );
}

#[tokio::test]
async fn fully_authenticated_staff_without_review_creates_no_approval() {
    // A valid second-factor session without the explicit reviewed reason is NOT approval:
    // refusal happens before any transaction opens at all.
    let mut harness = Harness::new();
    harness.uow.expect_begin().never();
    harness.uow.expect_commit().never();
    harness.uow.expect_rollback().never();
    harness.sessions.expect_check_current().never();
    harness.admins.expect_lock().never();
    harness.accounts.expect_lock_account().never();
    harness.accounts.expect_put_approval().never();
    harness.otps.expect_lock_change_proof().never();
    harness.crypto.expect_lookup_digest().never();
    assert_eq!(
        harness.service().execute(Harness::input(None)).await,
        Ok(ApprovalOutcome::Refused)
    );
}
