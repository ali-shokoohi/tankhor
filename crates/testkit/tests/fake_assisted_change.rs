//! T074: stateful assisted-rebind driver on one shared `FakeStore`.
//! `AssistedChange`/`AssistedInput` do not exist in `change_phone` until T076, so this is a
//! registered intended compile-only RED. The approval is created by the REAL approval
//! service and the proof by the REAL issuance/verification services, then the assisted
//! rebind varies every binding independently and shows audit failure leaves the original
//! number and BOTH one-use records unchanged.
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
        change_phone::{AssistedChange, AssistedInput, ChangeOutcome},
        request_otp::{ChangeSendRequest, RequestOtp, SendRequest, SendResult, SendStep},
        verify_change_otp::{ChangeVerifyInput, ChangeVerifyResult, VerifyChangeOtp},
        verify_otp::{VerifyInput, VerifyOtp, VerifyResult},
    },
    domain::{
        origin::{AccountSection, Intent, Origin, PriorSelection},
        otp::OtpPolicy,
        phone::normalize_phone,
    },
    ports::{
        AccountRecord, BindingDigest, ChangeProofId, ChangeScope, IdentityAuditEvent,
        IdentityCrypto, OperationKey, OriginClaims, OriginRecord, OriginRepository, OtpBinding,
        PhoneDigest, RatePolicy, ReviewReason, ReviewedApprovalId, SubmissionOutcome,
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
        FakeAccountRepository, FakeAnalyticsRepository, FakeIdentityAuditRepository,
        FakeIdentityCrypto, FakeIdentitySmsSender, FakeOriginRepository, FakeOtpRepository,
        FakeRateLimiter, FakeSessionRepository, IdentityState, IdentityWrite,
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
const PHONE_TAKEN: &str = "09120002002";
const PHONE_OTHER: &str = "09120007777";
const NET_A: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const BROWSER_A: BindingDigest = BindingDigest::new([1; 32]);
const BROWSER_B: BindingDigest = BindingDigest::new([2; 32]);
const FLOW: OperationKey = OperationKey::new([30; 32]);
const CASE: OperationKey = OperationKey::new([61; 32]);
const ACTOR: [u8; 32] = [60; 32];

fn admin_id() -> AdminId {
    "019a53a0-0000-7000-8000-000000000061".parse().unwrap()
}

fn limits(phone_limit: u32, network_limit: u32) -> RatePolicy {
    RatePolicy {
        phone_limit: phone_limit.try_into().unwrap(),
        network_limit: network_limit.try_into().unwrap(),
        window: Duration::minutes(4),
    }
}

fn console_session(complete: bool) -> SessionState {
    SessionState::try_from(SessionInput {
        id: "019a53a0-0000-7000-8000-000000000063"
            .parse::<SessionId>()
            .unwrap(),
        admin_id: admin_id(),
        epoch: SecurityEpoch::new(0),
        primary_verified: true,
        factor: complete.then_some(Factor::Passkey),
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
    audit: FakeIdentityAuditRepository,
    console: FakeSessionStore,
    admins: FakeAdminRepository,
    sms: FakeIdentitySmsSender,
}

impl Fixture {
    fn new() -> Self {
        let store = FakeStore::new();
        store.seed(|state| {
            state.admins.insert(
                admin_id(),
                AdminState::new(admin_id(), Eligibility::Active, SecurityEpoch::new(0)),
            );
            state.admin_sessions.insert(
                ACTOR,
                SessionRecord {
                    digest: ConsoleDigest::new(ACTOR),
                    state: console_session(true),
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
            audit: FakeIdentityAuditRepository::new(store.clone()),
            console: FakeSessionStore::new(store.clone()),
            admins: FakeAdminRepository::new(store.clone()),
            sms: FakeIdentitySmsSender::scripted([SubmissionOutcome::Accepted; 8]),
            store,
        }
    }

    fn committed(&self) -> IdentityState {
        self.store.try_read_committed().unwrap().identity
    }

    fn record(&self, account: AccountId) -> AccountRecord {
        self.committed().accounts.get(&account).unwrap().clone()
    }

    /// Sign one end-user in, prove the replacement number via the reviewed binding and
    /// approve that exact proof with a second-factor Console admin.
    async fn reviewed(
        &self,
    ) -> (
        AccountId,
        ReviewedApprovalId,
        ChangeProofId,
        UserChallengeId,
    ) {
        let account = self.bootstrap(PHONE_OLD, BROWSER_A, 1).await;
        let (proof, challenge) = self.issue_proof(account, PHONE_NEW, 63).await;
        let approval = self
            .approve_proof(
                account,
                proof,
                challenge,
                PHONE_NEW,
                ReviewReason::LostNumber,
            )
            .await;
        (account, approval, proof, challenge)
    }

    /// The owner boundary on every refusal: original number stands, BOTH one-use records
    /// remain unspent, and no attributed event exists.
    fn assert_unchanged(
        &self,
        account: AccountId,
        approval: ReviewedApprovalId,
        proof: ChangeProofId,
        before: &AccountRecord,
    ) {
        let after = self.record(account);
        assert_eq!(after.phone.digest, before.phone.digest);
        assert_eq!(after.phone_version, before.phone_version);
        assert!(
            self.committed()
                .approvals
                .get(&approval)
                .unwrap()
                .consumed_at
                .is_none()
        );
        assert!(
            self.committed()
                .proofs
                .get(&proof)
                .unwrap()
                .consumed_at
                .is_none()
        );
        assert!(self.audit_events().is_empty());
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
            proof_lifetime: Duration::minutes(10),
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
            approval_lifetime: Duration::minutes(5),
        }
    }

    fn assisted(&self) -> AssistedChange<'_> {
        AssistedChange {
            uow: &self.uow,
            accounts: &self.accounts,
            otps: &self.otps,
            crypto: &self.crypto,
            audit: &self.audit,
            clock: &self.clock,
        }
    }

    /// Create an account for `phone` through the real sign-in services.
    async fn bootstrap(&self, phone: &str, browser: BindingDigest, seed: u8) -> AccountId {
        let origin_key = OperationKey::new([80 + seed; 32]);
        let expires_at = NOW + Duration::minutes(8);
        let origin = self
            .crypto
            .sign_origin(&OriginClaims {
                origin: origin_key,
                browser,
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
                    browser,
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
                phone,
                browser,
                operation: OperationKey::new([seed * 4 + 1; 32]),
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
                phone,
                code: std::str::from_utf8(&digits).unwrap(),
                browser,
                network: NET_A,
                challenge,
                operation: OperationKey::new([seed * 4 + 2; 32]),
                origin: &origin,
            })
            .await
            .unwrap();
        let VerifyResult::Authenticated { .. } = verified else {
            panic!("expected a successful sign-in")
        };
        let digest = self.digest_of(phone).await;
        self.committed()
            .accounts
            .values()
            .find(|record| record.phone.digest == digest)
            .expect("bootstrap account")
            .id
    }

    /// Issue and verify a reviewed-replacement proof for `replacement_phone` on `account`.
    async fn issue_proof(
        &self,
        account: AccountId,
        replacement_phone: &str,
        operation: u8,
    ) -> (ChangeProofId, UserChallengeId) {
        let current = self.record(account);
        let scope = ChangeScope {
            account,
            phone_version: current.phone_version,
            phone: self.digest_of(replacement_phone).await,
            flow: FLOW,
        };
        let sent = self
            .request()
            .execute_change(ChangeSendRequest {
                phone: replacement_phone,
                browser: BROWSER_A,
                operation: OperationKey::new([operation; 32]),
                network: NET_A,
                binding: OtpBinding::ReviewedReplacement { case: CASE, scope },
            })
            .await
            .unwrap();
        let SendResult::Challenge {
            id: challenge,
            step: SendStep::EnterCode,
            ..
        } = sent
        else {
            panic!("expected an entered-code challenge")
        };
        let digits = *self.sms.captured().last().unwrap().code.expose();
        let verified = self
            .change_verify()
            .execute(ChangeVerifyInput {
                phone: replacement_phone,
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
        (proof, challenge)
    }

    /// Real reviewed approval over the exact proof (fresh fixture clock at NOW unless the
    /// caller advanced it).
    async fn approve_proof(
        &self,
        account: AccountId,
        proof: ChangeProofId,
        challenge: UserChallengeId,
        replacement_phone: &str,
        reason: ReviewReason,
    ) -> ReviewedApprovalId {
        let expected = self.record(account).phone_version;
        let outcome = self
            .approve()
            .execute(ApprovalInput {
                actor: ConsoleDigest::new(ACTOR),
                case: CASE,
                reason: Some(reason),
                account,
                expected_phone_version: expected,
                replacement: replacement_phone,
                proof,
                proof_challenge: challenge,
            })
            .await
            .unwrap();
        let ApprovalOutcome::Approved { approval } = outcome else {
            panic!("expected approval, got {outcome:?}")
        };
        approval
    }

    async fn run_assisted(
        &self,
        approval: ReviewedApprovalId,
        proof: ChangeProofId,
        challenge: UserChallengeId,
        expected_phone_version: u64,
        replacement: &str,
    ) -> Result<ChangeOutcome, kernel::error::DomainError> {
        self.assisted()
            .execute(AssistedInput {
                approval,
                proof,
                proof_challenge: challenge,
                expected_phone_version,
                replacement,
            })
            .await
    }

    fn audit_events(&self) -> Vec<(OperationKey, IdentityAuditEvent)> {
        self.committed()
            .audit
            .iter()
            .map(|(key, event)| (*key, event.clone()))
            .collect()
    }
}

#[tokio::test]
async fn assisted_inputs_vary_independently_and_refuse_unchanged() {
    // (a) An approval id never stored refuses: the genuine one stays untouched.
    let f = Fixture::new();
    let (account, approval, proof, challenge) = f.reviewed().await;
    let before = f.record(account);
    let bogus = ReviewedApprovalId::new([99; 32]);
    assert_eq!(
        f.run_assisted(bogus, proof, challenge, before.phone_version, PHONE_NEW)
            .await
            .unwrap(),
        ChangeOutcome::InvalidProof
    );
    // The genuine approval remains on record, and the bogus id is unrelated to it.
    assert!(f.committed().approvals.contains_key(&approval));
    f.assert_unchanged(account, approval, proof, &before);

    // (b) A DIFFERENT fresh proof for the same number is not the reviewed proof.
    let f = Fixture::new();
    let (account, approval, proof, _) = f.reviewed().await;
    f.clock.advance(Duration::seconds(2));
    let (other_proof, other_challenge) = f.issue_proof(account, PHONE_NEW, 65).await;
    let before = f.record(account);
    assert_eq!(
        f.run_assisted(
            approval,
            other_proof,
            other_challenge,
            before.phone_version,
            PHONE_NEW
        )
        .await
        .unwrap(),
        ChangeOutcome::InvalidProof
    );
    f.assert_unchanged(account, approval, proof, &before);

    // (c) A stale expected phone version conflicts before any consumption.
    let f = Fixture::new();
    let (account, approval, proof, challenge) = f.reviewed().await;
    let before = f.record(account);
    assert_eq!(
        f.run_assisted(
            approval,
            proof,
            challenge,
            before.phone_version + 5,
            PHONE_NEW
        )
        .await
        .unwrap(),
        ChangeOutcome::Conflict
    );
    f.assert_unchanged(account, approval, proof, &before);

    // (d) A replacement number different from the reviewed one refuses at the digest fence.
    let f = Fixture::new();
    let (account, approval, proof, challenge) = f.reviewed().await;
    let before = f.record(account);
    assert_eq!(
        f.run_assisted(
            approval,
            proof,
            challenge,
            before.phone_version,
            PHONE_OTHER
        )
        .await
        .unwrap(),
        ChangeOutcome::InvalidProof
    );
    f.assert_unchanged(account, approval, proof, &before);
}

#[tokio::test]
async fn assisted_reuse_spends_once_and_emits_one_attributed_event() {
    let f = Fixture::new();
    let account = f.bootstrap(PHONE_OLD, BROWSER_A, 1).await;
    let (proof, challenge) = f.issue_proof(account, PHONE_NEW, 63).await;
    let approval = f
        .approve_proof(
            account,
            proof,
            challenge,
            PHONE_NEW,
            ReviewReason::RecycledNumber,
        )
        .await;
    let before = f.record(account);
    let sessions_before: Vec<_> = f.committed().sessions.keys().copied().collect();
    let outcome = f
        .run_assisted(approval, proof, challenge, before.phone_version, PHONE_NEW)
        .await
        .unwrap();
    assert_eq!(outcome, ChangeOutcome::Changed { account });
    let after = f.record(account);
    assert_eq!(after.id, account);
    assert_eq!(after.phone.digest, f.digest_of(PHONE_NEW).await);
    assert_eq!(after.phone_version, before.phone_version + 1);
    assert_eq!(after.generation, before.generation);
    // Exactly one attributed audit event, bound to the approving actor and reviewed case.
    let events = f.audit_events();
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0],
        (
            OperationKey::new(*approval.as_bytes()),
            IdentityAuditEvent::AssistedPhoneChange {
                actor: admin_id(),
                case: CASE,
                reason: ReviewReason::RecycledNumber,
                occurred_at: NOW,
            }
        )
    );
    // Reuse of the spent approval refuses; nothing further changes.
    let outcome = f
        .run_assisted(approval, proof, challenge, before.phone_version, PHONE_NEW)
        .await
        .unwrap();
    assert_eq!(outcome, ChangeOutcome::InvalidProof);
    assert_eq!(f.record(account).phone_version, after.phone_version);
    assert_eq!(f.audit_events().len(), 1);
    assert_eq!(f.committed().accounts.len(), 1);
    let sessions_after: Vec<_> = f.committed().sessions.keys().copied().collect();
    assert_eq!(sessions_before, sessions_after);
}

#[tokio::test]
async fn assisted_conflicting_number_changes_nothing() {
    let f = Fixture::new();
    let account = f.bootstrap(PHONE_OLD, BROWSER_A, 1).await;
    let holder = f.bootstrap(PHONE_TAKEN, BROWSER_B, 2).await;
    let holder_before = f.record(holder);
    let (proof, challenge) = f.issue_proof(account, PHONE_TAKEN, 63).await;
    let approval = f
        .approve_proof(
            account,
            proof,
            challenge,
            PHONE_TAKEN,
            ReviewReason::LostNumber,
        )
        .await;
    let before = f.record(account);
    let outcome = f
        .run_assisted(
            approval,
            proof,
            challenge,
            before.phone_version,
            PHONE_TAKEN,
        )
        .await
        .unwrap();
    assert_eq!(outcome, ChangeOutcome::Conflict);
    assert_eq!(f.record(account).phone.digest, before.phone.digest);
    assert_eq!(f.record(account).phone_version, before.phone_version);
    assert_eq!(f.record(holder).phone.digest, holder_before.phone.digest);
    assert_eq!(
        f.committed().approvals.get(&approval).unwrap().consumed_at,
        None
    );
    assert_eq!(f.committed().proofs.get(&proof).unwrap().consumed_at, None);
    assert!(f.audit_events().is_empty());
    assert_eq!(f.committed().accounts.len(), 2);
}

#[tokio::test]
async fn audit_failure_rolls_back_then_retry_completes_once() {
    let f = Fixture::new();
    let account = f.bootstrap(PHONE_OLD, BROWSER_A, 1).await;
    let (proof, challenge) = f.issue_proof(account, PHONE_NEW, 63).await;
    let approval = f
        .approve_proof(
            account,
            proof,
            challenge,
            PHONE_NEW,
            ReviewReason::LostNumber,
        )
        .await;
    let before = f.record(account);
    let sessions_before: Vec<_> = f.committed().sessions.keys().copied().collect();

    // Audit append fails: the rebind AND both consumptions roll back, no event survives.
    f.store.fail_identity_write(IdentityWrite::Audit);
    assert!(
        f.run_assisted(approval, proof, challenge, before.phone_version, PHONE_NEW)
            .await
            .is_err()
    );
    let unchanged = f.record(account);
    assert_eq!(unchanged.phone.digest, before.phone.digest);
    assert_eq!(unchanged.phone_version, before.phone_version);
    assert_eq!(
        f.committed().approvals.get(&approval).unwrap().consumed_at,
        None
    );
    assert_eq!(f.committed().proofs.get(&proof).unwrap().consumed_at, None);
    assert!(f.audit_events().is_empty());

    // One retry after the transient failure completes once: same account, both spent,
    // exactly one attributed event, no sign-in, creation or merge.
    let outcome = f
        .run_assisted(approval, proof, challenge, before.phone_version, PHONE_NEW)
        .await
        .unwrap();
    assert_eq!(outcome, ChangeOutcome::Changed { account });
    let after = f.record(account);
    assert_eq!(after.id, account);
    assert_eq!(after.phone.digest, f.digest_of(PHONE_NEW).await);
    assert_eq!(after.phone_version, before.phone_version + 1);
    assert_eq!(
        f.committed().approvals.get(&approval).unwrap().consumed_at,
        Some(NOW)
    );
    assert!(
        f.committed()
            .proofs
            .get(&proof)
            .unwrap()
            .consumed_at
            .is_some()
    );
    let events = f.audit_events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, OperationKey::new(*approval.as_bytes()));
    assert_eq!(f.committed().accounts.len(), 1);
    let sessions_after: Vec<_> = f.committed().sessions.keys().copied().collect();
    assert_eq!(sessions_before, sessions_after);
}
