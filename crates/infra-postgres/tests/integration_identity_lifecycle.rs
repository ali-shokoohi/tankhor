#[path = "support/publication.rs"]
mod publication;

use std::num::NonZeroU32;

use admin::{
    application::publish::{Publish, PublishInput},
    domain::{
        change_revision::{ChangeSubject, ChangeValue},
        publication::PublicationState,
        settings::{SettingKey, SettingValue},
    },
};
use identity::{
    application::{
        access::CurrentAccount,
        finalise_deletion::FinaliseDeletion,
        origins::OriginFlows,
        request_deletion::{Confirmation, Disclosure, DisclosureQuote, RequestDeletion},
        request_otp::{RequestOtp, SendRequest, SendResult},
        verify_otp::{VerifyInput, VerifyOtp, VerifyResult},
    },
    domain::{
        origin::{AccountSection, Intent, Origin, PriorSelection},
        otp::OtpPolicy,
    },
    ports::{
        Bearer, BindingDigest, DueDeletion, FrozenDeletion, IdentityCrypto, OperationKey,
        RatePolicy, SubmissionOutcome, Tokens,
    },
};
use infra_postgres::{
    identity::{
        PostgresAccountRepository, PostgresAnalyticsRepository, PostgresIdentityAuditRepository,
        PostgresIdentityRateLimiter, PostgresIdentitySessionRepository, PostgresOriginRepository,
        PostgresOtpRepository,
    },
    publication_repository::PostgresPublicationRepository,
    session_store::PostgresSessionStore,
    settings_repository::PostgresSettingsRepository,
    unit_of_work::PostgresUnitOfWork,
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{AccountId, ChangeId},
    ports::{
        clock::Clock,
        unit_of_work::{TransactionMode, TxHandle, UnitOfWork},
    },
};
use publication::{RealPublicationFixture, id, now};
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
use time::{Duration, OffsetDateTime};

struct Adapter {
    uow: PostgresUnitOfWork,
    accounts: PostgresAccountRepository,
    otps: PostgresOtpRepository,
    sessions: PostgresIdentitySessionRepository,
    origins: PostgresOriginRepository,
    rates: PostgresIdentityRateLimiter,
    audit: PostgresIdentityAuditRepository,
    analytics: PostgresAnalyticsRepository,
    settings: PostgresSettingsRepository,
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
            origins: PostgresOriginRepository::new(uow.clone()),
            rates: PostgresIdentityRateLimiter::new(uow.clone()),
            audit: PostgresIdentityAuditRepository::new(uow.clone()),
            settings: PostgresSettingsRepository::new(uow.clone()),
            uow,
        }
    }

    fn sweep<'a>(&'a self, clock: &'a dyn Clock, uow: &'a dyn UnitOfWork) -> FinaliseDeletion<'a> {
        FinaliseDeletion {
            uow,
            clock,
            accounts: &self.accounts,
            audit: &self.audit,
        }
    }
}

struct Fixture {
    publication: RealPublicationFixture,
    a: Adapter,
    b: Adapter,
    observer: PgPool,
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
        publication
            .seed_setting(
                SettingKey::AccountRecoveryDays,
                SettingValue::Number(30),
                710,
            )
            .await;
        Self {
            publication,
            a,
            b,
            observer,
            clock: FixedClock::new(now()),
            ids: SequenceIdGenerator::new(10_000),
            crypto: FakeIdentityCrypto::default(),
            sms: FakeIdentitySmsSender::scripted([SubmissionOutcome::Accepted; 8]),
        }
    }

    fn access<'a>(&'a self, adapter: &'a Adapter) -> CurrentAccount<'a> {
        CurrentAccount {
            uow: &adapter.uow,
            accounts: &adapter.accounts,
            sessions: &adapter.sessions,
            clock: &self.clock,
            crypto: &self.crypto,
        }
    }

    fn deletion<'a>(&'a self, adapter: &'a Adapter) -> RequestDeletion<'a> {
        RequestDeletion {
            access: self.access(adapter),
            settings: &adapter.settings,
            otps: &adapter.otps,
            analytics: &adapter.analytics,
            ids: &self.ids,
            review_lifetime: Duration::minutes(5),
        }
    }

    async fn prepare(&self, phone: &str, tag: u8) -> Prepared {
        let browser = BindingDigest::new([tag; 32]);
        let origin = OriginFlows {
            uow: &self.a.uow,
            analytics: &self.a.analytics,
            origins: &self.a.origins,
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
        let SendResult::Challenge { id, .. } = (RequestOtp {
            uow: &self.a.uow,
            analytics: &self.a.analytics,
            accounts: &self.a.accounts,
            otps: &self.a.otps,
            rates: &self.a.rates,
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
        })
        .execute(SendRequest {
            phone,
            browser,
            operation: OperationKey::new([tag; 32]),
            network: "127.0.0.1".parse().unwrap(),
        })
        .await
        .unwrap() else {
            panic!("expected prepared challenge")
        };
        let capture = self.sms.captured();
        let captured = capture.last().unwrap();
        assert_eq!(captured.challenge, id);
        Prepared {
            browser,
            origin,
            id,
            attempt: OperationKey::new([tag + 100; 32]),
            code: *captured.code.expose(),
        }
    }

    async fn verify(&self, phone: &str, proof: &Prepared) -> VerifyResult {
        VerifyOtp {
            uow: &self.b.uow,
            analytics: &self.b.analytics,
            accounts: &self.b.accounts,
            otps: &self.b.otps,
            sessions: &self.b.sessions,
            origins: &self.b.origins,
            rates: &self.b.rates,
            clock: &self.clock,
            ids: &self.ids,
            crypto: &self.crypto,
            rate: rates(),
            session_lifetime: Duration::days(45),
        }
        .execute(VerifyInput {
            phone,
            browser: proof.browser,
            network: "127.0.0.1".parse().unwrap(),
            challenge: proof.id,
            code: std::str::from_utf8(&proof.code).unwrap(),
            operation: proof.attempt,
            origin: &proof.origin,
        })
        .await
        .unwrap()
    }

    async fn sign_in(&self, phone: &str, tag: u8) -> (AccountId, Bearer) {
        let VerifyResult::Authenticated {
            account, bearer, ..
        } = self.verify(phone, &self.prepare(phone, tag).await).await
        else {
            panic!("expected signed-in account")
        };
        (account, bearer)
    }

    async fn freeze(&self, account: AccountId, bearer: &Bearer, tag: u8) -> FrozenDeletion {
        let quote = Some(DisclosureQuote {
            account,
            amount: Tokens(120),
            decision: OperationKey::new([tag; 32]),
        });
        let Disclosure::Reviewed(review) =
            self.deletion(&self.a).review(bearer, quote).await.unwrap()
        else {
            panic!("expected server-reviewed fixture terms")
        };
        let service = self.deletion(&self.a);
        let other = self.deletion(&self.b);
        let competing = OperationKey::new([tag + 1; 32]);
        let operation = OperationKey::new([tag; 32]);
        let (a, b) = tokio::join!(
            service.confirm(bearer, &review, quote, operation, true),
            other.confirm(bearer, &review, quote, competing, true)
        );
        match (a.unwrap(), b.unwrap()) {
            (Confirmation::Confirmed(terms), Confirmation::Denied)
            | (Confirmation::Denied, Confirmation::Confirmed(terms)) => terms,
            _ => panic!("exactly one confirmation should freeze a request"),
        }
    }

    async fn publish_shorter(&self) {
        let f = &self.publication;
        let actor = f.seed_scheduler_session().await;
        f.seed_approved_change(
            id::<ChangeId>(700),
            id(701),
            id(702),
            id(703),
            ChangeSubject::Setting(SettingKey::AccountRecoveryDays),
            ChangeValue::Number(14),
            id(710),
            None,
        )
        .await;
        let publications = PostgresPublicationRepository::new(f.uow.clone());
        let sessions = PostgresSessionStore::new(f.uow.clone());
        let published = Publish {
            uow: &f.uow,
            sessions: &sessions,
            admins: &f.admins,
            settings: &f.settings,
            flags: &f.flags,
            changes: &f.changes,
            publications: &publications,
            audit: &f.audits,
            clock: &self.clock,
            ids: &self.ids,
            capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
        }
        .execute(PublishInput {
            actor,
            change: id::<ChangeId>(700).to_string(),
            approval: id::<kernel::ids::ApprovalId>(702).to_string(),
            urgent: true,
        })
        .await
        .unwrap();
        assert_eq!(published.state(), PublicationState::Completed);
    }

    async fn disposition(&self, terms: &FrozenDeletion) -> (String, OffsetDateTime, bool, i64) {
        sqlx::query_as("SELECT status, deadline, account_id IS NULL AND operation_key IS NULL AND disclosed IS NULL,
            (SELECT count(*) FROM identity_audit WHERE request_id=$1) FROM identity_deletions WHERE id=$1")
            .bind(terms.id.as_uuid()).fetch_one(&self.observer).await.unwrap()
    }
}

struct Prepared {
    browser: BindingDigest,
    origin: identity::ports::SignedOrigin,
    id: kernel::ids::UserChallengeId,
    attempt: OperationKey,
    code: [u8; 6],
}

fn rates() -> RatePolicy {
    RatePolicy {
        phone_limit: 12.try_into().unwrap(),
        network_limit: 12.try_into().unwrap(),
        window: Duration::minutes(5),
    }
}

const PHONE_A: &str = "09120001561";
const PHONE_B: &str = "09120001562";

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn published_shorter_window_preserves_pending_deadline(
    pool: PgPoolOptions,
    options: PgConnectOptions,
) {
    let f = Fixture::new(pool, options).await;
    let (account, bearer) = f.sign_in(PHONE_A, 1).await;
    let old = f.freeze(account, &bearer, 20).await;
    assert_eq!(old.deadline, now() + Duration::days(30));
    f.publish_shorter().await;
    let (new_account, new_bearer) = f.sign_in(PHONE_B, 2).await;
    let new = f.freeze(new_account, &new_bearer, 30).await;
    assert_eq!(new.deadline, now() + Duration::days(14));
    assert_eq!(
        f.disposition(&old).await,
        ("pending".into(), old.deadline, false, 0)
    );
    f.clock.advance(Duration::days(29));
    let sweep = f.a.sweep(&f.clock, &f.a.uow);
    let page = sweep.scan(None, NonZeroU32::MIN).await.unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].request, new.id);
    let proof = f.prepare(PHONE_A, 3).await;
    assert!(
        matches!(f.verify(PHONE_A, &proof).await, VerifyResult::Authenticated { account: restored, .. } if restored == account)
    );
    assert_eq!(f.disposition(&old).await.0, "restored");
    let current = f.prepare(PHONE_A, 4).await;
    let VerifyResult::Authenticated { bearer, .. } = f.verify(PHONE_A, &current).await else {
        panic!("restored account must sign in normally");
    };
    let later = f.freeze(account, &bearer, 40).await;
    f.clock.advance(Duration::days(14));
    assert!(
        sweep
            .finalise(DueDeletion {
                request: later.id,
                deadline: later.deadline
            })
            .await
            .unwrap()
    );
    let cancelled_handoffs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM identity_deletions WHERE id=$1")
            .bind(old.id.as_uuid())
            .fetch_one(&f.observer)
            .await
            .unwrap();
    assert_eq!(
        cancelled_handoffs, 0,
        "a restored request must never produce a handoff on later erasure"
    );
    let phone = identity::domain::phone::normalize_phone(PHONE_A).unwrap();
    let key = f.crypto.phone_rate_key(&phone).await.unwrap();
    let remaining: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM identity_rate_windows WHERE NOT network AND scope_key=$1",
    )
    .bind(key.as_bytes().as_slice())
    .fetch_one(&f.observer)
    .await
    .unwrap();
    assert_eq!(
        remaining, 0,
        "phone-scoped throttle keys must be scrubbed with the identity"
    );
}

// Signal only after finalisation has locked its request and is about to sample time.
struct HeldClock<'a> {
    real: &'a FixedClock,
    entered: &'a tokio::sync::Notify,
    resume: &'a tokio::sync::Notify,
}

#[async_trait::async_trait]
impl Clock for HeldClock<'_> {
    async fn now(&self) -> Result<OffsetDateTime, DomainError> {
        self.entered.notify_one();
        self.resume.notified().await;
        self.real.now().await
    }
}

struct CommitFault<'a> {
    inner: &'a PostgresUnitOfWork,
    acknowledge: bool,
}

#[async_trait::async_trait]
impl UnitOfWork for CommitFault<'_> {
    async fn begin(&self, mode: TransactionMode) -> Result<TxHandle, DomainError> {
        self.inner.begin(mode).await
    }
    async fn commit(&self, tx: TxHandle) -> Result<(), DomainError> {
        if self.acknowledge {
            self.inner.commit(tx).await?;
            Err(DomainError::unknown_commit(ErrorCode::CommitOutcomeUnknown))
        } else {
            self.inner.rollback(tx).await?;
            Err(DomainError::conflict(ErrorCode::StaleRevision))
        }
    }
    async fn rollback(&self, tx: TxHandle) -> Result<(), DomainError> {
        self.inner.rollback(tx).await
    }
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn at_deadline_restore_loses_to_locked_sweep(pool: PgPoolOptions, options: PgConnectOptions) {
    let f = Fixture::new(pool, options).await;
    let (account, bearer) = f.sign_in(PHONE_A, 1).await;
    let terms = f.freeze(account, &bearer, 20).await;
    f.clock.advance(Duration::days(30) - Duration::SECOND);
    let proof = f.prepare(PHONE_A, 2).await;
    let mut page =
        f.a.sweep(&FixedClock::new(terms.deadline), &f.a.uow)
            .scan(None, NonZeroU32::MIN)
            .await
            .unwrap();
    assert_eq!(page.len(), 1);
    let candidate = page.pop().unwrap();
    let entered = tokio::sync::Notify::new();
    let resume = tokio::sync::Notify::new();
    let held = HeldClock {
        real: &f.clock,
        entered: &entered,
        resume: &resume,
    };
    let rollback = CommitFault {
        inner: &f.a.uow,
        acknowledge: false,
    };
    let sweep = f.a.sweep(&held, &rollback);
    let sweep_attempt = sweep.finalise(candidate);
    let restore_attempt = async {
        entered.notified().await;
        assert_eq!(f.disposition(&terms).await.0, "pending");
        f.clock.advance(Duration::SECOND);
        resume.notify_one();
        f.verify(PHONE_A, &proof).await
    };
    let (rolled_back, refused) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(sweep_attempt, restore_attempt)
    })
    .await
    .unwrap();
    assert_eq!(rolled_back.unwrap_err().code(), ErrorCode::StaleRevision);
    assert!(!matches!(refused, VerifyResult::Authenticated { .. }));
    assert_eq!(
        f.disposition(&terms).await,
        ("pending".into(), terms.deadline, false, 0)
    );
    let lost = CommitFault {
        inner: &f.a.uow,
        acknowledge: true,
    };
    assert_eq!(
        f.a.sweep(&f.clock, &lost)
            .finalise(candidate)
            .await
            .unwrap_err()
            .code(),
        ErrorCode::CommitOutcomeUnknown
    );
    assert!(
        !f.b.sweep(&f.clock, &f.b.uow)
            .finalise(candidate)
            .await
            .unwrap()
    );
    assert_eq!(
        f.disposition(&terms).await,
        ("erased".into(), terms.deadline, true, 1)
    );
}
