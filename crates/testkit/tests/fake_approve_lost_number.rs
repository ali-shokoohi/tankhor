//! T071: stateful approval driver on one shared `FakeStore` with the real Console
//! session/admin fakes. The service module `identity::application::approve_lost_number`
//! does not exist until T072, so this driver is a registered intended compile-only RED.
use std::net::{IpAddr, Ipv4Addr};

use admin::{
    domain::{
        admin_state::{AdminState, Eligibility, SecurityEpoch},
        audit::Factor,
        auth_state::BindingDigest as ConsoleDigest,
        session_state::{SessionInput, SessionState},
    },
    ports::session_store::SessionRecord,
};
use identity::{
    application::{
        approve_lost_number::{ApprovalInput, ApprovalOutcome, ApproveLostNumber},
        request_otp::{ChangeSendRequest, RequestOtp, SendRequest, SendResult},
        verify_change_otp::{ChangeVerifyInput, ChangeVerifyResult, VerifyChangeOtp},
        verify_otp::{VerifyInput, VerifyOtp, VerifyResult},
    },
    domain::{
        origin::{AccountSection, Intent, Origin, PriorSelection},
        otp::OtpPolicy,
        phone::normalize_phone,
    },
    ports::{
        AccountRecord, BindingDigest, ChangeProofId, ChangeScope, IdentityCrypto, OperationKey,
        OriginClaims, OriginRecord, OriginRepository, OtpBinding, PhoneDigest, RatePolicy,
        ReviewReason, ReviewedApprovalId, SubmissionOutcome,
    },
};
use kernel::{
    ids::{AccountId, AdminId, SessionId, UserChallengeId},
    ports::unit_of_work::{TransactionMode, UnitOfWork},
};
use testkit::fakes::{
    admin_repository::FakeAdminRepository,
    clock::FixedClock,
    id_generator::SequenceIdGenerator,
    identity::{
        FakeAccountRepository, FakeAnalyticsRepository, FakeIdentityCrypto, FakeIdentitySmsSender,
        FakeOriginRepository, FakeOtpRepository, FakeRateLimiter, FakeSessionRepository,
        IdentityState, IdentityWrite,
    },
    session_store::FakeSessionStore,
    store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const TTL: Duration = Duration::minutes(2);
const PHONE_OLD: &str = "09120001001";
const PHONE_NEW: &str = "09120009999";
const NET_A: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const BROWSER_A: BindingDigest = BindingDigest::new([1; 32]);
const ACTOR: ConsoleDigest = ConsoleDigest::new([60; 32]);
const CASE: OperationKey = OperationKey::new([61; 32]);
const CASE_OTHER: OperationKey = OperationKey::new([64; 32]);
const PROOF_OP: OperationKey = OperationKey::new([63; 32]);
const FLOW: OperationKey = OperationKey::new([30; 32]);
const PROOF_LIFETIME: Duration = Duration::minutes(10);
const APPROVAL_LIFETIME: Duration = Duration::minutes(5);

fn limits(phone_limit: u32, network_limit: u32) -> RatePolicy {
    RatePolicy {
        phone_limit: phone_limit.try_into().unwrap(),
        network_limit: network_limit.try_into().unwrap(),
        window: Duration::minutes(4),
    }
}

fn admin_id() -> AdminId {
    "019a53a0-0000-7000-8000-000000000061".parse().unwrap()
}

fn session_id() -> SessionId {
    "019a53a0-0000-7000-8000-000000000063".parse().unwrap()
}

fn admin_with_epoch(epoch: u64) -> AdminState {
    AdminState::new(admin_id(), Eligibility::Active, SecurityEpoch::new(epoch))
}

fn console_session(complete_factor: bool, epoch: u64) -> SessionState {
    SessionState::try_from(SessionInput {
        id: session_id(),
        admin_id: admin_id(),
        epoch: SecurityEpoch::new(epoch),
        primary_verified: true,
        factor: complete_factor.then_some(Factor::Passkey),
        issued_at: NOW - Duration::SECOND,
        expires_at: NOW + Duration::minutes(5),
        idle_timeout: Duration::minutes(5),
    })
    .unwrap()
}

struct Fixture {
    store: FakeStore,
    uow: FakeUnitOfWork,
    clock: FixedClock,
    ids: SequenceIdGenerator,
    crypto: FakeIdentityCrypto,
    analytics: FakeAnalyticsRepository,
    accounts: FakeAccountRepository,
    otps: FakeOtpRepository,
    rates: FakeRateLimiter,
    origins: FakeOriginRepository,
    sessions: FakeSessionRepository,
    sms: FakeIdentitySmsSender,
    console: FakeSessionStore,
    admins: FakeAdminRepository,
}

impl Fixture {
    /// Seed a Console admin plus one session under `ACTOR`; `complete_factor=false`
    /// models a primary-only (second factor unverified) login.
    fn new(complete_factor: bool) -> Self {
        let store = FakeStore::new();
        store.seed(|state| {
            state.admins.insert(admin_id(), admin_with_epoch(0));
            state.admin_sessions.insert(
                *ACTOR.as_bytes(),
                SessionRecord {
                    digest: ACTOR,
                    state: console_session(complete_factor, 0),
                },
            );
        });
        Self {
            uow: FakeUnitOfWork::new(store.clone()),
            clock: FixedClock::new(NOW),
            ids: SequenceIdGenerator::new(1),
            crypto: FakeIdentityCrypto::default(),
            analytics: FakeAnalyticsRepository::new(store.clone()),
            accounts: FakeAccountRepository::new(store.clone()),
            otps: FakeOtpRepository::new(store.clone()),
            rates: FakeRateLimiter::new(store.clone()),
            origins: FakeOriginRepository::new(store.clone()),
            sessions: FakeSessionRepository::new(store.clone()),
            sms: FakeIdentitySmsSender::scripted([SubmissionOutcome::Accepted; 8]),
            console: FakeSessionStore::new(store.clone()),
            admins: FakeAdminRepository::new(store.clone()),
            store,
        }
    }

    fn committed(&self) -> IdentityState {
        self.store.try_read_committed().unwrap().identity
    }

    fn record(&self, account: AccountId) -> AccountRecord {
        self.committed().accounts.get(&account).unwrap().clone()
    }

    async fn digest_of(&self, phone: &str) -> PhoneDigest {
        self.crypto
            .lookup_digest(&normalize_phone(phone).unwrap())
            .await
            .unwrap()
    }

    fn request(&self) -> RequestOtp<'_> {
        RequestOtp {
            uow: &self.uow,
            accounts: &self.accounts,
            otps: &self.otps,
            rates: &self.rates,
            clock: &self.clock,
            ids: &self.ids,
            crypto: &self.crypto,
            analytics: &self.analytics,
            primary: &self.sms,
            secondary: &self.sms,
            policy: OtpPolicy::new(
                TTL,
                Duration::SECOND,
                4.try_into().unwrap(),
                limits(8, 8),
                limits(8, 8),
            )
            .unwrap(),
        }
    }

    fn change_verify(&self) -> VerifyChangeOtp<'_> {
        VerifyChangeOtp {
            uow: &self.uow,
            otps: &self.otps,
            rates: &self.rates,
            clock: &self.clock,
            crypto: &self.crypto,
            rate: limits(8, 8),
            proof_lifetime: PROOF_LIFETIME,
        }
    }

    fn approve(&self) -> ApproveLostNumber<'_> {
        ApproveLostNumber {
            uow: &self.uow,
            sessions: &self.console,
            admins: &self.admins,
            accounts: &self.accounts,
            otps: &self.otps,
            crypto: &self.crypto,
            clock: &self.clock,
            approval_lifetime: APPROVAL_LIFETIME,
        }
    }

    /// Create the subject account through the ordinary sign-in services.
    async fn bootstrap(&self) -> AccountId {
        let origin_key = OperationKey::new([81; 32]);
        let expires_at = NOW + Duration::minutes(8);
        let origin = self
            .crypto
            .sign_origin(&OriginClaims {
                origin: origin_key,
                browser: BROWSER_A,
                expires_at,
            })
            .await
            .unwrap();
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        self.origins
            .put_origin(
                &mut tx,
                &OriginRecord {
                    key: origin_key,
                    browser: BROWSER_A,
                    expires_at,
                    selection: Origin::new(
                        PriorSelection::SafeExit,
                        Intent::Account(AccountSection::Account),
                    )
                    .encode()
                    .unwrap(),
                },
            )
            .await
            .unwrap();
        self.uow.commit(tx).await.unwrap();
        let sent = self
            .request()
            .execute(SendRequest {
                phone: PHONE_OLD,
                browser: BROWSER_A,
                operation: OperationKey::new([1; 32]),
                network: NET_A,
            })
            .await
            .unwrap();
        let SendResult::Challenge { id: challenge, .. } = sent else {
            panic!("expected a challenge")
        };
        let digits = *self.sms.captured().last().unwrap().code.expose();
        let verify = VerifyOtp {
            uow: &self.uow,
            accounts: &self.accounts,
            otps: &self.otps,
            sessions: &self.sessions,
            origins: &self.origins,
            rates: &self.rates,
            clock: &self.clock,
            ids: &self.ids,
            crypto: &self.crypto,
            analytics: &self.analytics,
            rate: limits(8, 8),
            session_lifetime: Duration::days(2),
        };
        let verified = verify
            .execute(VerifyInput {
                phone: PHONE_OLD,
                code: std::str::from_utf8(&digits).unwrap(),
                browser: BROWSER_A,
                network: NET_A,
                challenge,
                operation: OperationKey::new([2; 32]),
                origin: &origin,
            })
            .await
            .unwrap();
        assert!(matches!(verified, VerifyResult::Authenticated { .. }));
        let digest = self.digest_of(PHONE_OLD).await;
        self.committed()
            .accounts
            .values()
            .find(|record| record.phone.digest == digest)
            .expect("bootstrap account")
            .id
    }

    /// The replacement claimant proves the NEW number without possessing the old one:
    /// reviewed-purpose issuance then verification yields exactly one bound proof.
    async fn issue_reviewed_proof(
        &self,
        account: AccountId,
    ) -> (ChangeProofId, UserChallengeId, ChangeScope) {
        let current = self.record(account);
        let scope = ChangeScope {
            account,
            phone_version: current.phone_version,
            phone: self.digest_of(PHONE_NEW).await,
            flow: FLOW,
        };
        let sent = self
            .request()
            .execute_change(ChangeSendRequest {
                phone: PHONE_NEW,
                browser: BROWSER_A,
                operation: PROOF_OP,
                network: NET_A,
                binding: OtpBinding::ReviewedReplacement { case: CASE, scope },
            })
            .await
            .unwrap();
        let SendResult::Challenge {
            id: challenge,
            step: identity::application::request_otp::SendStep::EnterCode,
            ..
        } = sent
        else {
            panic!("expected an entered-code challenge, got {sent:?}")
        };
        let digits = *self.sms.captured().last().unwrap().code.expose();
        let verified = self
            .change_verify()
            .execute(ChangeVerifyInput {
                phone: PHONE_NEW,
                code: std::str::from_utf8(&digits).unwrap(),
                browser: BROWSER_A,
                network: NET_A,
                challenge,
            })
            .await
            .unwrap();
        let ChangeVerifyResult::Recorded { proof, .. } = verified else {
            panic!("expected a bound proof")
        };
        (proof, challenge, scope)
    }

    fn input(
        account: AccountId,
        expected_phone_version: u64,
        proof: ChangeProofId,
        challenge: UserChallengeId,
        case: OperationKey,
        reason: Option<ReviewReason>,
        replacement: &str,
    ) -> ApprovalInput<'_> {
        ApprovalInput {
            actor: ACTOR,
            case,
            reason,
            account,
            expected_phone_version,
            replacement,
            proof,
            proof_challenge: challenge,
        }
    }

    fn bump_admin_epoch(&self) {
        self.store.seed(|state| {
            state.admins.insert(admin_id(), admin_with_epoch(1));
        });
    }
}

#[tokio::test]
async fn approved_action_persists_all_bindings_and_derived_actor_once() {
    let f = Fixture::new(true);
    let account = f.bootstrap().await;
    let current = f.record(account);
    let (proof, challenge, scope) = f.issue_reviewed_proof(account).await;
    let outcome = f
        .approve()
        .execute(Fixture::input(
            account,
            current.phone_version,
            proof,
            challenge,
            CASE,
            Some(ReviewReason::LostNumber),
            PHONE_NEW,
        ))
        .await
        .unwrap();
    assert_eq!(
        outcome,
        ApprovalOutcome::Approved {
            approval: ReviewedApprovalId::new(*proof.as_bytes())
        }
    );
    let approvals = &f.committed().approvals;
    assert_eq!(approvals.len(), 1);
    let stored = approvals.values().next().unwrap();
    assert_eq!(stored.id, ReviewedApprovalId::new(*proof.as_bytes()));
    assert_eq!(stored.case, CASE);
    assert_eq!(stored.reason, ReviewReason::LostNumber);
    // Actor is DERIVED from the verified Console session; the input carries no actor field.
    assert_eq!(stored.actor, admin_id());
    assert_eq!(stored.proof, proof);
    assert_eq!(stored.scope, scope);
    assert_eq!(stored.expires_at, NOW + APPROVAL_LIFETIME);
    assert!(stored.consumed_at.is_none());
    // Approval alone never rebinds or consumes the proof.
    let after = f.record(account);
    assert_eq!(after.phone.digest, current.phone.digest);
    assert_eq!(after.phone_version, current.phone_version);
    assert!(
        f.committed()
            .proofs
            .get(&proof)
            .unwrap()
            .consumed_at
            .is_none()
    );
    // A second attempt for the same proof cannot create another approval.
    let second = f
        .approve()
        .execute(Fixture::input(
            account,
            current.phone_version,
            proof,
            challenge,
            CASE,
            Some(ReviewReason::LostNumber),
            PHONE_NEW,
        ))
        .await;
    assert!(
        matches!(second, Ok(ApprovalOutcome::Refused) | Err(_)),
        "duplicate approval must not be stored"
    );
    assert_eq!(f.committed().approvals.len(), 1);
}

#[tokio::test]
async fn case_id_or_signed_in_admin_alone_yields_no_approval() {
    let f = Fixture::new(true);
    let account = f.bootstrap().await;
    let current = f.record(account);
    let (proof, challenge, _scope) = f.issue_reviewed_proof(account).await;
    // The claimant's fresh proof and an authenticated Console session are NOT enough:
    // the reviewed case key must match the binding the proof was issued under.
    let outcome = f
        .approve()
        .execute(Fixture::input(
            account,
            current.phone_version,
            proof,
            challenge,
            CASE_OTHER,
            Some(ReviewReason::LostNumber),
            PHONE_NEW,
        ))
        .await
        .unwrap();
    assert_eq!(outcome, ApprovalOutcome::Refused);
    assert!(f.committed().approvals.is_empty());
    assert!(
        f.committed()
            .proofs
            .get(&proof)
            .unwrap()
            .consumed_at
            .is_none()
    );
    assert!(f.committed().audit.is_empty());
}

#[tokio::test]
async fn staff_without_completed_second_factor_cannot_approve() {
    // Session seeded with the primary factor only (no passkey/TOTP verification).
    let f = Fixture::new(false);
    let account = f.bootstrap().await;
    let current = f.record(account);
    let (proof, challenge, _scope) = f.issue_reviewed_proof(account).await;
    let outcome = f
        .approve()
        .execute(Fixture::input(
            account,
            current.phone_version,
            proof,
            challenge,
            CASE,
            Some(ReviewReason::LostNumber),
            PHONE_NEW,
        ))
        .await
        .unwrap();
    assert_eq!(outcome, ApprovalOutcome::Refused);
    assert!(f.committed().approvals.is_empty());
    assert!(
        f.committed()
            .proofs
            .get(&proof)
            .unwrap()
            .consumed_at
            .is_none()
    );
}

#[tokio::test]
async fn fully_authenticated_staff_without_review_creates_no_approval() {
    let f = Fixture::new(true);
    let account = f.bootstrap().await;
    let current = f.record(account);
    let (proof, challenge, _scope) = f.issue_reviewed_proof(account).await;
    // Valid second factor but no explicit reviewed reason: nothing is persisted.
    let outcome = f
        .approve()
        .execute(Fixture::input(
            account,
            current.phone_version,
            proof,
            challenge,
            CASE,
            None,
            PHONE_NEW,
        ))
        .await
        .unwrap();
    assert_eq!(outcome, ApprovalOutcome::Refused);
    assert!(f.committed().approvals.is_empty());
    let after = f.record(account);
    assert_eq!(after.phone.digest, current.phone.digest);
    assert_eq!(after.phone_version, current.phone_version);
}

#[tokio::test]
async fn authority_changed_or_rolled_back_approval_leaves_nothing() {
    // Authority changed after login: a previously sufficient read-only session must fail.
    let f = Fixture::new(true);
    let account = f.bootstrap().await;
    let current = f.record(account);
    let (proof, challenge, _scope) = f.issue_reviewed_proof(account).await;
    f.bump_admin_epoch();
    let outcome = f
        .approve()
        .execute(Fixture::input(
            account,
            current.phone_version,
            proof,
            challenge,
            CASE,
            Some(ReviewReason::LostNumber),
            PHONE_NEW,
        ))
        .await
        .unwrap();
    assert_eq!(outcome, ApprovalOutcome::Refused);
    assert!(f.committed().approvals.is_empty());

    // Injected failure on the approval write rolls the whole action back.
    let f = Fixture::new(true);
    let account = f.bootstrap().await;
    let current = f.record(account);
    let (proof, challenge, _scope) = f.issue_reviewed_proof(account).await;
    f.store.fail_identity_write(IdentityWrite::Approval);
    let attempted = f
        .approve()
        .execute(Fixture::input(
            account,
            current.phone_version,
            proof,
            challenge,
            CASE,
            Some(ReviewReason::LostNumber),
            PHONE_NEW,
        ))
        .await;
    assert!(attempted.is_err(), "approval write failure must propagate");
    assert!(f.committed().approvals.is_empty());
    assert!(
        f.committed()
            .proofs
            .get(&proof)
            .unwrap()
            .consumed_at
            .is_none()
    );
    // Retry after the transient failure succeeds exactly once.
    let outcome = f
        .approve()
        .execute(Fixture::input(
            account,
            current.phone_version,
            proof,
            challenge,
            CASE,
            Some(ReviewReason::LostNumber),
            PHONE_NEW,
        ))
        .await
        .unwrap();
    assert!(matches!(outcome, ApprovalOutcome::Approved { .. }));
    assert_eq!(f.committed().approvals.len(), 1);
}
