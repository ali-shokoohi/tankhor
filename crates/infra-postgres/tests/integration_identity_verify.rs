use std::net::{IpAddr, Ipv4Addr};

use identity::{
    application::{
        request_otp::{RequestOtp, SendRequest, SendResult},
        verify_otp::{VerifyInput, VerifyOtp, VerifyResult},
    },
    domain::{
        origin::{AccountSection, Intent, Origin, PriorSelection},
        otp::OtpPolicy,
    },
    ports::{
        BindingDigest, IdentityCrypto, OperationKey, OriginClaims, OriginDisposition, OriginRecord,
        OriginRepository, RatePolicy, SignedOrigin, SubmissionOutcome,
    },
};
use infra_postgres::{
    identity::{
        PostgresAccountRepository, PostgresAnalyticsRepository, PostgresIdentityRateLimiter,
        PostgresIdentitySessionRepository, PostgresOriginRepository, PostgresOtpRepository,
    },
    unit_of_work::PostgresUnitOfWork,
};
use kernel::{
    ids::UserChallengeId,
    ports::unit_of_work::{TransactionMode, UnitOfWork},
};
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

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const PHONE: &str = "09120001551";
const SAME: &str = "+۹۸۹۱۲۰۰۰۱۵۵۱";
const OTHER: &str = "09120001552";
const NET_A: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const NET_B: IpAddr = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2));

fn rates(phone: u32, network: u32) -> RatePolicy {
    RatePolicy {
        phone_limit: phone.try_into().unwrap(),
        network_limit: network.try_into().unwrap(),
        window: Duration::minutes(5),
    }
}

struct Adapter {
    uow: PostgresUnitOfWork,
    accounts: PostgresAccountRepository,
    otps: PostgresOtpRepository,
    origins: PostgresOriginRepository,
    sessions: PostgresIdentitySessionRepository,
    limiter: PostgresIdentityRateLimiter,
    analytics: PostgresAnalyticsRepository,
}

impl Adapter {
    async fn new(db: &FixtureDatabase) -> Self {
        let uow = PostgresUnitOfWork::new(db.connect_runtime_pool(1).await.unwrap());
        uow.verify_restricted_runtime_role().await.unwrap();
        Self {
            accounts: PostgresAccountRepository::new(uow.clone()),
            otps: PostgresOtpRepository::new(uow.clone()),
            analytics: PostgresAnalyticsRepository::new(uow.clone()),
            origins: PostgresOriginRepository::new(uow.clone()),
            sessions: PostgresIdentitySessionRepository::new(uow.clone()),
            limiter: PostgresIdentityRateLimiter::new(uow.clone()),
            uow,
        }
    }
}

struct Proof {
    challenge: UserChallengeId,
    browser: BindingDigest,
    origin: SignedOrigin,
    digits: [u8; 6],
}

impl Proof {
    fn input<'a>(&'a self, phone: &'a str, network: IpAddr, attempt: u8) -> VerifyInput<'a> {
        VerifyInput {
            phone,
            code: std::str::from_utf8(&self.digits).unwrap(),
            browser: self.browser,
            network,
            challenge: self.challenge,
            operation: OperationKey::new([attempt; 32]),
            origin: &self.origin,
        }
    }
}

struct Fixture {
    db: FixtureDatabase,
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
        Self {
            a: Adapter::new(&db).await,
            b: Adapter::new(&db).await,
            observer: db.connect_runtime_pool(1).await.unwrap(),
            db,
            clock: FixedClock::new(NOW),
            ids: SequenceIdGenerator::new(1),
            crypto: FakeIdentityCrypto::default(),
            sms: FakeIdentitySmsSender::scripted([SubmissionOutcome::Accepted; 4]),
        }
    }

    async fn origin(&self, key: OperationKey, browser: BindingDigest) -> SignedOrigin {
        let expires_at = NOW + Duration::minutes(3);
        let mut tx = self.a.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        self.a
            .origins
            .put_origin(
                &mut tx,
                &OriginRecord {
                    key,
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
        self.a.uow.commit(tx).await.unwrap();
        self.crypto
            .sign_origin(&OriginClaims {
                origin: key,
                browser,
                expires_at,
            })
            .await
            .unwrap()
    }

    async fn issue(&self, phone: &str, key: u8) -> Proof {
        let browser = BindingDigest::new([key; 32]);
        let origin = self.origin(OperationKey::new([key; 32]), browser).await;
        let service = RequestOtp {
            uow: &self.a.uow,
            analytics: &self.a.analytics,
            accounts: &self.a.accounts,
            otps: &self.a.otps,
            rates: &self.a.limiter,
            clock: &self.clock,
            ids: &self.ids,
            crypto: &self.crypto,
            primary: &self.sms,
            secondary: &self.sms,
            policy: OtpPolicy::new(
                Duration::MINUTE,
                Duration::SECOND,
                3.try_into().unwrap(),
                rates(8, 8),
                rates(8, 8),
            )
            .unwrap(),
        };
        let SendResult::Challenge { id: challenge, .. } = service
            .execute(SendRequest {
                phone,
                browser,
                network: NET_A,
                operation: OperationKey::new([key; 32]),
            })
            .await
            .unwrap()
        else {
            panic!("expected dispatched challenge")
        };
        let capture = self.sms.captured();
        let sms = capture.last().unwrap();
        assert_eq!(sms.challenge, challenge);
        Proof {
            challenge,
            browser,
            origin,
            digits: *sms.code.expose(),
        }
    }

    fn verify<'a>(&'a self, adapter: &'a Adapter, rate: RatePolicy) -> VerifyOtp<'a> {
        VerifyOtp {
            uow: &adapter.uow,
            analytics: &adapter.analytics,
            accounts: &adapter.accounts,
            otps: &adapter.otps,
            sessions: &adapter.sessions,
            origins: &adapter.origins,
            rates: &adapter.limiter,
            clock: &self.clock,
            ids: &self.ids,
            crypto: &self.crypto,
            rate,
            session_lifetime: Duration::days(2),
        }
    }

    async fn counts(&self) -> (i64, i64, i64, i64) {
        sqlx::query_as("SELECT (SELECT count(*) FROM identity_accounts), (SELECT count(*) FROM identity_sessions), (SELECT count(*) FROM identity_challenges WHERE state='consumed'), (SELECT count(*) FROM identity_origins WHERE disposition='resume')")
            .fetch_one(&self.observer).await.unwrap()
    }

    async fn close(self) {
        self.a.uow.close().await;
        self.b.uow.close().await;
        self.observer.close().await;
        self.db.close().await;
    }
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn two_verifiers_consume_one_challenge_once(pool: PgPoolOptions, options: PgConnectOptions) {
    let f = Fixture::new(pool, options).await;
    let p = f.issue(PHONE, 1).await;
    let a = f.verify(&f.a, rates(8, 8));
    let b = f.verify(&f.b, rates(8, 8));
    let (one, two) = tokio::join!(
        a.execute(p.input(PHONE, NET_A, 10)),
        b.execute(p.input(SAME, NET_B, 11))
    );
    let count = [one.unwrap(), two.unwrap()]
        .iter()
        .filter(|r| matches!(r, VerifyResult::Authenticated { .. }))
        .count();
    assert_eq!(count, 1);
    assert_eq!(f.counts().await, (1, 1, 1, 1));
    f.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn concurrent_first_verify_one_account_two_independent_sessions(
    pool: PgPoolOptions,
    options: PgConnectOptions,
) {
    let f = Fixture::new(pool, options).await;
    let pa = f.issue(PHONE, 1).await;
    f.clock.advance(Duration::SECOND);
    let pb = f.issue(SAME, 2).await;
    assert_ne!(pa.challenge, pb.challenge);
    assert_ne!(pa.browser, pb.browser);
    let a = f.verify(&f.a, rates(8, 8));
    let b = f.verify(&f.b, rates(8, 8));
    let (one, two) = tokio::join!(
        a.execute(pa.input(PHONE, NET_A, 10)),
        b.execute(pb.input(SAME, NET_B, 11))
    );
    let VerifyResult::Authenticated { bearer: one, .. } = one.unwrap() else {
        panic!("first browser did not authenticate")
    };
    let VerifyResult::Authenticated { bearer: two, .. } = two.unwrap() else {
        panic!("second browser did not authenticate")
    };
    assert_ne!(one, two);
    assert_eq!(f.counts().await, (1, 2, 2, 2));
    let account_count: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT account_id) FROM identity_sessions WHERE revoked_at IS NULL",
    )
    .fetch_one(&f.observer)
    .await
    .unwrap();
    assert_eq!(account_count, 1);
    f.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn concurrent_verify_limits_charge_both_scopes_on_refusal(
    pool: PgPoolOptions,
    options: PgConnectOptions,
) {
    let f = Fixture::new(pool, options).await;
    let pa = f.issue(PHONE, 1).await;
    let pb = f.issue(OTHER, 2).await;
    let a = f.verify(&f.a, rates(1, 1));
    let b = f.verify(&f.b, rates(1, 1));
    let wrong = if pa.digits == *b"111111" {
        "222222"
    } else {
        "111111"
    };
    let (one, two) = tokio::join!(
        a.execute(VerifyInput {
            code: wrong,
            ..pa.input(PHONE, NET_A, 10)
        }),
        b.execute(VerifyInput {
            code: wrong,
            ..pa.input(SAME, NET_B, 11)
        }),
    );
    let results = [one.unwrap(), two.unwrap()];
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, VerifyResult::WrongCode))
            .count(),
        1
    );
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, VerifyResult::Throttled { .. }))
            .count(),
        1
    );
    let (one, two) = tokio::join!(
        a.execute(pb.input(OTHER, NET_A, 12)),
        b.execute(pb.input(OTHER, NET_B, 13))
    );
    for result in [one.unwrap(), two.unwrap()] {
        assert!(matches!(result, VerifyResult::Throttled { .. }));
    }
    let counts: Vec<(bool, i64)> = sqlx::query_as(
        "SELECT network,count FROM identity_rate_windows WHERE verify ORDER BY network,count",
    )
    .fetch_all(&f.observer)
    .await
    .unwrap();
    assert_eq!(counts, [(false, 2), (false, 2), (true, 2), (true, 2)]);
    assert_eq!(f.counts().await, (0, 0, 0, 0));
    f.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn origin_write_refusal_rolls_back_then_valid_origin_can_be_retried(
    pool: PgPoolOptions,
    options: PgConnectOptions,
) {
    let f = Fixture::new(pool, options).await;
    let p = f.issue(PHONE, 1).await;
    let key = OperationKey::new([90; 32]);
    let cancelled = f.origin(key, p.browser).await;
    let mut tx = f.b.uow.begin(TransactionMode::ReadWrite).await.unwrap();
    f.b.origins
        .take_origin(&mut tx, key, p.browser, OriginDisposition::Cancel, NOW)
        .await
        .unwrap();
    f.b.uow.commit(tx).await.unwrap();
    let service = f.verify(&f.a, rates(8, 8));
    let outcome = service
        .execute(VerifyInput {
            origin: &cancelled,
            ..p.input(PHONE, NET_A, 10)
        })
        .await;
    assert!(!matches!(outcome, Ok(VerifyResult::Authenticated { .. })));
    assert_eq!(f.counts().await, (0, 0, 0, 0));
    assert!(matches!(
        service.execute(p.input(PHONE, NET_A, 10)).await.unwrap(),
        VerifyResult::Authenticated { .. }
    ));
    assert_eq!(f.counts().await, (1, 1, 1, 1));
    f.close().await;
}
