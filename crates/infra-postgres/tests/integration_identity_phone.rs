//! T075: assisted phone rebind on real PostgreSQL under restricted roles. The service items
//! `AssistedChange`/`AssistedInput` do not exist until T076, so this registered driver is an
//! intended compile-only RED (fixture setup never runs, zero executed assertions).
use std::{
    net::{IpAddr, Ipv4Addr},
    sync::atomic::{AtomicBool, Ordering},
};

use async_trait::async_trait;
use identity::{
    application::{
        approve_lost_number::{ApprovalInput, ApprovalOutcome, ApproveLostNumber},
        change_phone::{AssistedChange, AssistedInput, ChangeOutcome},
        origins::OriginFlows,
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
        AccountRepository, BindingDigest, ChangeProofId, ChangeScope, IdentityAuditEvent,
        IdentityAuditRepository, IdentityCrypto, OperationKey, OtpBinding, RatePolicy,
        ReviewReason, ReviewedApprovalId, SubmissionOutcome,
    },
};
use infra_postgres::{
    admin_repository::PostgresAdminRepository,
    identity::{
        PostgresAccountRepository, PostgresAnalyticsRepository, PostgresIdentityAuditRepository,
        PostgresIdentityRateLimiter, PostgresIdentitySessionRepository, PostgresOtpRepository,
    },
    session_store::PostgresSessionStore,
    unit_of_work::PostgresUnitOfWork,
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{AccountId, UserChallengeId},
    ports::unit_of_work::{TransactionMode, TxHandle, UnitOfWork},
};
use publication::{RealPublicationFixture, now, scheduler_admin};
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use testkit::{
    fakes::{
        clock::FixedClock,
        id_generator::SequenceIdGenerator,
        identity::{FakeIdentityCrypto, FakeIdentitySmsSender},
    },
    fixtures::database::FixtureDatabase,
};
use time::Duration;

#[path = "support/publication.rs"]
mod publication;

const NET_A: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const PH_OLD: &str = "09120006001";
const PH_NEW: &str = "09120006002";
const PH_TAKEN: &str = "09120006003";
const CASE_ONE: OperationKey = OperationKey::new([61; 32]);
const CASE_TWO: OperationKey = OperationKey::new([62; 32]);
const FLOW: OperationKey = OperationKey::new([30; 32]);

fn rates() -> RatePolicy {
    RatePolicy {
        phone_limit: 12.try_into().unwrap(),
        network_limit: 12.try_into().unwrap(),
        window: Duration::minutes(5),
    }
}

struct Adapter {
    uow: PostgresUnitOfWork,
    accounts: PostgresAccountRepository,
    otps: PostgresOtpRepository,
    sessions: PostgresIdentitySessionRepository,
    origins: infra_postgres::identity::PostgresOriginRepository,
    rates: PostgresIdentityRateLimiter,
    audit: PostgresIdentityAuditRepository,
    analytics: PostgresAnalyticsRepository,
    console: PostgresSessionStore,
    admins: PostgresAdminRepository,
}

impl Adapter {
    async fn new(db: &FixtureDatabase) -> Self {
        let uow = PostgresUnitOfWork::new(db.connect_runtime_pool(1).await.unwrap());
        uow.verify_restricted_runtime_role().await.unwrap();
        Self {
            accounts: PostgresAccountRepository::new(uow.clone()),
            otps: PostgresOtpRepository::new(uow.clone()),
            analytics: PostgresAnalyticsRepository::new(uow.clone()),
            sessions: PostgresIdentitySessionRepository::new(uow.clone()),
            origins: infra_postgres::identity::PostgresOriginRepository::new(uow.clone()),
            rates: PostgresIdentityRateLimiter::new(uow.clone()),
            audit: PostgresIdentityAuditRepository::new(uow.clone()),
            console: PostgresSessionStore::new(uow.clone()),
            admins: PostgresAdminRepository::new(uow.clone()),
            uow,
        }
    }
}

struct Fixture {
    a: Adapter,
    b: Adapter,
    observer: PgPool,
    _publication: RealPublicationFixture,
    actor: admin::domain::auth_state::BindingDigest,
    clock: FixedClock,
    ids: SequenceIdGenerator,
    crypto: FakeIdentityCrypto,
    sms: FakeIdentitySmsSender,
}

impl Fixture {
    async fn new(pool: PgPoolOptions, options: PgConnectOptions) -> Self {
        let db = FixtureDatabase::connect(pool, options).await.unwrap();
        let a = Adapter::new(&db).await;
        let b = Adapter::new(&db).await;
        let observer = db.connect_runtime_pool(1).await.unwrap();
        let publication = RealPublicationFixture::connect(db).await;
        publication.seed_admins().await;
        let actor = publication.seed_scheduler_session().await;
        Self {
            a,
            b,
            observer,
            actor,
            _publication: publication,
            clock: FixedClock::new(now()),
            ids: SequenceIdGenerator::new(20_000),
            crypto: FakeIdentityCrypto::default(),
            sms: FakeIdentitySmsSender::scripted([SubmissionOutcome::Accepted; 12]),
        }
    }

    fn request<'a>(&'a self, ad: &'a Adapter) -> RequestOtp<'a> {
        RequestOtp {
            uow: &ad.uow,
            analytics: &ad.analytics,
            accounts: &ad.accounts,
            otps: &ad.otps,
            rates: &ad.rates,
            clock: &self.clock,
            ids: &self.ids,
            crypto: &self.crypto,
            primary: &self.sms,
            secondary: &self.sms,
            policy: OtpPolicy::new(
                Duration::minutes(3),
                Duration::SECOND,
                3.try_into().unwrap(),
                rates(),
                rates(),
            )
            .unwrap(),
        }
    }

    async fn sign_in(&self, ad: &Adapter, phone: &str, tag: u8) -> AccountId {
        let browser = BindingDigest::new([tag; 32]);
        let origin = OriginFlows {
            uow: &ad.uow,
            analytics: &ad.analytics,
            origins: &ad.origins,
            clock: &self.clock,
            crypto: &self.crypto,
        }
        .capture(
            browser,
            &Origin::new(
                PriorSelection::SafeExit,
                Intent::Account(AccountSection::Account),
            ),
            Duration::minutes(5),
        )
        .await
        .unwrap();
        let sent = self
            .request(ad)
            .execute(SendRequest {
                phone,
                browser,
                operation: OperationKey::new([tag; 32]),
                network: NET_A,
            })
            .await
            .unwrap();
        let SendResult::Challenge { id: challenge, .. } = sent else {
            panic!("expected a sign-in challenge")
        };
        let digits = *self.sms.captured().last().unwrap().code.expose();
        let verified = VerifyOtp {
            uow: &ad.uow,
            analytics: &ad.analytics,
            accounts: &ad.accounts,
            otps: &ad.otps,
            sessions: &ad.sessions,
            origins: &ad.origins,
            rates: &ad.rates,
            clock: &self.clock,
            ids: &self.ids,
            crypto: &self.crypto,
            rate: rates(),
            session_lifetime: Duration::days(45),
        }
        .execute(VerifyInput {
            phone,
            code: std::str::from_utf8(&digits).unwrap(),
            browser,
            network: NET_A,
            challenge,
            operation: OperationKey::new([tag + 100; 32]),
            origin: &origin,
        })
        .await
        .unwrap();
        let VerifyResult::Authenticated { account, .. } = verified else {
            panic!("expected a successful sign-in")
        };
        account
    }

    async fn phone_version(&self, ad: &Adapter, account: AccountId) -> u64 {
        let mut tx = ad.uow.begin(TransactionMode::ReadOnly).await.unwrap();
        let record = ad
            .accounts
            .lock_account(&mut tx, account)
            .await
            .unwrap()
            .expect("account row");
        ad.uow.commit(tx).await.unwrap();
        record.phone_version
    }

    async fn issue_proof(
        &self,
        ad: &Adapter,
        account: AccountId,
        replacement: &str,
        tag: u8,
        case: OperationKey,
    ) -> (ChangeProofId, UserChallengeId) {
        let browser = BindingDigest::new([tag; 32]);
        let phone = self
            .crypto
            .lookup_digest(&normalize_phone(replacement).unwrap())
            .await
            .unwrap();
        let scope = ChangeScope {
            account,
            phone_version: self.phone_version(ad, account).await,
            phone,
            flow: FLOW,
        };
        let sent = self
            .request(ad)
            .execute_change(ChangeSendRequest {
                phone: replacement,
                browser,
                operation: OperationKey::new([tag + 60; 32]),
                network: NET_A,
                binding: OtpBinding::ReviewedReplacement { case, scope },
            })
            .await
            .unwrap();
        let SendResult::Challenge { id: challenge, .. } = sent else {
            panic!("expected a replacement challenge")
        };
        let digits = *self.sms.captured().last().unwrap().code.expose();
        let verified = VerifyChangeOtp {
            uow: &ad.uow,
            otps: &ad.otps,
            rates: &ad.rates,
            clock: &self.clock,
            crypto: &self.crypto,
            rate: rates(),
            proof_lifetime: Duration::minutes(10),
        }
        .execute(ChangeVerifyInput {
            phone: replacement,
            code: std::str::from_utf8(&digits).unwrap(),
            browser,
            network: NET_A,
            challenge,
        })
        .await
        .unwrap();
        let ChangeVerifyResult::Recorded { proof, .. } = verified else {
            panic!("expected a bound replacement proof")
        };
        (proof, challenge)
    }

    #[allow(clippy::too_many_arguments)]
    async fn approve(
        &self,
        ad: &Adapter,
        case: OperationKey,
        reason: ReviewReason,
        account: AccountId,
        version: u64,
        replacement: &str,
        proof: ChangeProofId,
        challenge: UserChallengeId,
    ) -> ReviewedApprovalId {
        let service = ApproveLostNumber {
            uow: &ad.uow,
            sessions: &ad.console,
            admins: &ad.admins,
            accounts: &ad.accounts,
            otps: &ad.otps,
            crypto: &self.crypto,
            clock: &self.clock,
            approval_lifetime: Duration::minutes(5),
        };
        let ApprovalOutcome::Approved { approval } = service
            .execute(ApprovalInput {
                actor: self.actor.clone(),
                case,
                reason: Some(reason),
                account,
                expected_phone_version: version,
                replacement,
                proof,
                proof_challenge: challenge,
            })
            .await
            .unwrap()
        else {
            panic!("expected one reviewed approval")
        };
        approval
    }

    // Harness-only: every argument is an independently locked spend material under test.
    #[allow(clippy::too_many_arguments)]
    async fn assisted_with(
        &self,
        ad: &Adapter,
        audit: &dyn IdentityAuditRepository,
        approval: ReviewedApprovalId,
        proof: ChangeProofId,
        challenge: UserChallengeId,
        version: u64,
        replacement: &str,
    ) -> Result<ChangeOutcome, DomainError> {
        AssistedChange {
            uow: &ad.uow,
            accounts: &ad.accounts,
            otps: &ad.otps,
            crypto: &self.crypto,
            audit,
            clock: &self.clock,
        }
        .execute(AssistedInput {
            approval,
            proof,
            proof_challenge: challenge,
            expected_phone_version: version,
            replacement,
        })
        .await
    }

    async fn account_state(&self, account: AccountId) -> (Vec<u8>, i64) {
        sqlx::query_as("SELECT phone_digest, phone_version FROM identity_accounts WHERE id = $1")
            .bind(account.as_uuid())
            .fetch_one(&self.observer)
            .await
            .unwrap()
    }

    async fn approval_unspent(&self, approval: ReviewedApprovalId) -> bool {
        sqlx::query_scalar("SELECT consumed_at IS NULL FROM identity_approvals WHERE id = $1")
            .bind(approval.as_bytes().as_slice())
            .fetch_one(&self.observer)
            .await
            .unwrap()
    }

    async fn proof_unspent(&self, proof: ChangeProofId) -> bool {
        sqlx::query_scalar("SELECT consumed_at IS NULL FROM identity_change_proofs WHERE id = $1")
            .bind(proof.as_bytes().as_slice())
            .fetch_one(&self.observer)
            .await
            .unwrap()
    }

    async fn audit_rows(&self, event_key: OperationKey) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM identity_audit WHERE event_key = $1")
            .bind(event_key.as_bytes().as_slice())
            .fetch_one(&self.observer)
            .await
            .unwrap()
    }

    async fn attributed_rows(&self, event_key: OperationKey, approval: ReviewedApprovalId) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM identity_audit a \
             JOIN identity_approvals p ON p.id = $2 \
             WHERE a.event_key = $1 AND a.actor_id = p.actor_id \
               AND a.case_key = p.case_key AND a.reason = p.reason",
        )
        .bind(event_key.as_bytes().as_slice())
        .bind(approval.as_bytes().as_slice())
        .fetch_one(&self.observer)
        .await
        .unwrap()
    }

    async fn account_count(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM identity_accounts")
            .fetch_one(&self.observer)
            .await
            .unwrap()
    }
}

/// Wraps the real audit adapter; on the first append it stages the correct event and then
/// attempts the SAME event key with a conflicting payload. The append-only guard proven by
/// the T017/T018 contract suites must reject that within the transaction, failing the
/// rebind exactly as a dead audit sink would.
struct GuardedAudit {
    inner: PostgresIdentityAuditRepository,
    armed: AtomicBool,
}

#[async_trait]
impl IdentityAuditRepository for GuardedAudit {
    async fn append(
        &self,
        tx: &mut TxHandle,
        event_key: OperationKey,
        event: &IdentityAuditEvent,
    ) -> Result<(), DomainError> {
        self.inner.append(tx, event_key, event).await?;
        if self.armed.swap(false, Ordering::SeqCst) {
            let conflicting = IdentityAuditEvent::AssistedPhoneChange {
                actor: scheduler_admin(),
                case: OperationKey::new([99; 32]),
                reason: ReviewReason::LostNumber,
                occurred_at: now(),
            };
            return match self.inner.append(tx, event_key, &conflicting).await {
                Err(error) => Err(error),
                Ok(()) => Err(DomainError::conflict(ErrorCode::StaleRevision)),
            };
        }
        Ok(())
    }
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn phone_rebind_conflict_rolls_back_with_audit(
    pool: PgPoolOptions,
    options: PgConnectOptions,
) {
    let f = Fixture::new(pool, options).await;

    // 1) Original account by ordinary sign-in.
    let original = f.sign_in(&f.a, PH_OLD, 1).await;
    let version = f.phone_version(&f.a, original).await;
    let (proof, challenge) = f.issue_proof(&f.a, original, PH_NEW, 2, CASE_ONE).await;
    let approval = f
        .approve(
            &f.a,
            CASE_ONE,
            ReviewReason::RecycledNumber,
            original,
            version,
            PH_NEW,
            proof,
            challenge,
        )
        .await;
    let event_key = OperationKey::new(*approval.as_bytes());

    // 2) Failed attributed audit append rolls back the rebind AND both one-use consumptions:
    //    the original number and both records remain exactly as before (owner boundary).
    let guarded = GuardedAudit {
        inner: PostgresIdentityAuditRepository::new(f.a.uow.clone()),
        armed: AtomicBool::new(true),
    };
    let failure = f
        .assisted_with(&f.a, &guarded, approval, proof, challenge, version, PH_NEW)
        .await;
    assert!(
        failure.is_err(),
        "staged audit conflict must fail the rebind"
    );
    let (digest, steps) = f.account_state(original).await;
    let old_digest = *f
        .crypto
        .lookup_digest(&normalize_phone(PH_OLD).unwrap())
        .await
        .unwrap()
        .as_bytes();
    assert_eq!(digest, old_digest, "number unchanged after audit failure");
    assert_eq!(steps, i64::try_from(version).unwrap());
    assert!(f.approval_unspent(approval).await);
    assert!(f.proof_unspent(proof).await);
    assert_eq!(f.audit_rows(event_key).await, 0);

    // 3) Competing live claim: a replacement number already owned refuses with Conflict,
    //    consuming nothing and recording nothing.
    let taken = f.sign_in(&f.b, PH_TAKEN, 3).await;
    let taken_before = f.account_state(taken).await;
    let (proof2, challenge2) = f.issue_proof(&f.a, original, PH_TAKEN, 4, CASE_TWO).await;
    let approval2 = f
        .approve(
            &f.a,
            CASE_TWO,
            ReviewReason::LostNumber,
            original,
            version,
            PH_TAKEN,
            proof2,
            challenge2,
        )
        .await;
    let outcome = f
        .assisted_with(
            &f.a, &f.a.audit, approval2, proof2, challenge2, version, PH_TAKEN,
        )
        .await
        .unwrap();
    assert_eq!(outcome, ChangeOutcome::Conflict);
    assert_eq!(
        f.audit_rows(OperationKey::new(*approval2.as_bytes())).await,
        0
    );
    let (digest_again, version_again) = f.account_state(original).await;
    assert_eq!(digest_again, old_digest);
    assert_eq!(version_again, i64::try_from(version).unwrap());
    assert!(f.approval_unspent(approval2).await);
    assert!(f.proof_unspent(proof2).await);

    // 4) Two consumers race on the one valid approval/proof: exactly one commits and the
    //    committed row carries one attributed audit event keyed to the approval.
    let left = f.assisted_with(
        &f.a, &f.a.audit, approval, proof, challenge, version, PH_NEW,
    );
    let right = f.assisted_with(
        &f.b, &f.b.audit, approval, proof, challenge, version, PH_NEW,
    );
    let (l, r) = tokio::join!(left, right);
    let mut committed = 0;
    for outcome in [l, r] {
        if matches!(outcome, Ok(ChangeOutcome::Changed { account }) if account == original) {
            committed += 1;
        }
    }
    assert_eq!(committed, 1, "exactly one assisted rebind may commit");
    let (digest, steps) = f.account_state(original).await;
    let new_digest = *f
        .crypto
        .lookup_digest(&normalize_phone(PH_NEW).unwrap())
        .await
        .unwrap()
        .as_bytes();
    assert_eq!(
        digest, new_digest,
        "replacement number bound to the SAME account id"
    );
    assert_eq!(
        steps,
        i64::try_from(version + 1).unwrap(),
        "one version step only"
    );
    assert!(!f.approval_unspent(approval).await);
    assert!(!f.proof_unspent(proof).await);
    assert_eq!(f.audit_rows(event_key).await, 1);
    assert_eq!(f.attributed_rows(event_key, approval).await, 1);
    assert_eq!(
        f.account_state(taken).await,
        taken_before,
        "the holder of the taken number is untouched: no merge"
    );
    assert_eq!(f.account_count().await, 2, "no account created or merged");
}
