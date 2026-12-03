use std::net::{IpAddr, Ipv4Addr};

use identity::{
    application::request_otp::{RequestOtp, SendRequest, SendResult, SendStep},
    domain::otp::OtpPolicy,
    ports::{
        BindingDigest, ChallengeState, OperationKey, OriginRecord, OriginRepository, RatePolicy,
        SmsSender, SubmissionOutcome, UserOtpSms,
    },
};
use kernel::{
    error::ErrorCode,
    ids::UserChallengeId,
    ports::unit_of_work::{TransactionMode, UnitOfWork},
};
use testkit::fakes::{
    clock::FixedClock,
    id_generator::SequenceIdGenerator,
    identity::{
        FakeAccountRepository, FakeAnalyticsRepository, FakeIdentityCrypto, FakeIdentitySmsSender,
        FakeOriginRepository, FakeOtpRepository, FakeRateLimiter,
    },
    store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};
use time::{Duration, OffsetDateTime};
use tokio::sync::Notify;

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const BROWSER: BindingDigest = BindingDigest::new([1; 32]);
const COOLDOWN: Duration = Duration::seconds(20);
const WINDOW: Duration = Duration::minutes(5);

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
    primary: FakeIdentitySmsSender,
    secondary: FakeIdentitySmsSender,
}

impl Fixture {
    fn new(
        primary: impl IntoIterator<Item = SubmissionOutcome>,
        secondary: impl IntoIterator<Item = SubmissionOutcome>,
    ) -> Self {
        let store = FakeStore::new();
        Self {
            uow: FakeUnitOfWork::new(store.clone()),
            clock: FixedClock::new(NOW),
            ids: SequenceIdGenerator::new(1),
            crypto: FakeIdentityCrypto::default(),
            analytics: FakeAnalyticsRepository::new(store.clone()),
            accounts: FakeAccountRepository::new(store.clone()),
            otps: FakeOtpRepository::new(store.clone()),
            rates: FakeRateLimiter::new(store.clone()),
            primary: FakeIdentitySmsSender::scripted(primary),
            secondary: FakeIdentitySmsSender::scripted(secondary),
            store,
        }
    }

    fn service(&self) -> RequestOtp<'_> {
        let rates = RatePolicy {
            phone_limit: 2.try_into().unwrap(),
            network_limit: 3.try_into().unwrap(),
            window: WINDOW,
        };
        RequestOtp {
            uow: &self.uow,
            analytics: &self.analytics,
            accounts: &self.accounts,
            otps: &self.otps,
            rates: &self.rates,
            clock: &self.clock,
            ids: &self.ids,
            crypto: &self.crypto,
            primary: &self.primary,
            secondary: &self.secondary,
            policy: OtpPolicy::new(
                Duration::MINUTE,
                COOLDOWN,
                3.try_into().unwrap(),
                rates,
                rates,
            )
            .unwrap(),
        }
    }
}

fn send(phone: &str, key: u8) -> SendRequest<'_> {
    SendRequest {
        phone,
        browser: BROWSER,
        operation: OperationKey::new([key; 32]),
        network: IpAddr::V4(Ipv4Addr::LOCALHOST),
    }
}

fn expect_challenge(result: SendResult, step: SendStep) -> UserChallengeId {
    let SendResult::Challenge {
        id, step: observed, ..
    } = result
    else {
        panic!("expected challenge");
    };
    assert_eq!(observed, step);
    id
}

#[tokio::test]
async fn resend_wait_survives_spelling_and_provider_switch() {
    use SubmissionOutcome::{Accepted, Unavailable, Unknown};

    let f = Fixture::new([Unavailable, Unknown], [Accepted]);
    let service = f.service();
    let initial = service.execute(send("۰۹۱۲۰۰۰۰۰۰۱", 1)).await.unwrap();
    let first = expect_challenge(initial, SendStep::EnterCode);
    assert_eq!(f.primary.captured(), f.secondary.captured());
    assert_eq!(f.primary.captured().len(), 1);

    let duplicate = service.execute(send("+989120000001", 1)).await.unwrap();
    assert_eq!(duplicate, initial);
    let different_browser = SendRequest {
        browser: BindingDigest::new([2; 32]),
        ..send("09120000001", 1)
    };
    assert_eq!(
        service.execute(different_browser).await.unwrap_err().code(),
        ErrorCode::IdempotencyConflict
    );
    assert_eq!(
        service.execute(send("+989120000001", 2)).await.unwrap(),
        SendResult::WaitUntil(NOW + COOLDOWN),
    );
    assert_eq!(f.primary.captured().len(), 1);
    assert_eq!(f.secondary.captured().len(), 1);

    f.clock.advance(COOLDOWN);
    let unknown = service.execute(send("+۹۸۹۱۲۰۰۰۰۰۰۱", 3)).await.unwrap();
    let second = expect_challenge(unknown, SendStep::Uncertain);
    assert_ne!(first, second);
    assert_eq!(
        unknown,
        service.execute(send("09120000001", 3)).await.unwrap()
    );
    assert_eq!(f.primary.captured().len(), 2);
    assert_eq!(f.secondary.captured().len(), 1);
    let committed = f.store.try_read_committed().unwrap();
    assert_eq!(
        committed.identity.challenges[&first].state,
        ChallengeState::Superseded
    );
    assert_eq!(
        committed.identity.challenges[&second].state,
        ChallengeState::Pending
    );
    assert_eq!(committed.identity.challenges[&first].attempts_left, 3);
    assert!(committed.identity.accounts.is_empty());
}

#[tokio::test]
async fn fixed_windows_charge_both_scopes_and_reset_at_equality() {
    use SubmissionOutcome::Accepted;

    let f = Fixture::new([Accepted; 4], []);
    let service = f.service();
    for key in 1..=2 {
        expect_challenge(
            service.execute(send("09120000001", key)).await.unwrap(),
            SendStep::EnterCode,
        );
        f.clock.advance(COOLDOWN);
    }
    assert_eq!(
        service.execute(send("+989120000001", 3)).await.unwrap(),
        SendResult::WaitUntil(NOW + WINDOW)
    );
    assert_eq!(
        service.execute(send("09120000002", 4)).await.unwrap(),
        SendResult::WaitUntil(NOW + WINDOW)
    );
    assert_eq!(f.primary.captured().len(), 2);
    f.clock.set(NOW + WINDOW);
    expect_challenge(
        service.execute(send("09120000001", 5)).await.unwrap(),
        SendStep::EnterCode,
    );
    assert_eq!(f.primary.captured().len(), 3);
}

struct PausedSender {
    received: Notify,
    release: Notify,
}

#[async_trait::async_trait]
impl SmsSender for PausedSender {
    async fn send_otp(&self, _: UserOtpSms) -> SubmissionOutcome {
        self.received.notify_one();
        self.release.notified().await;
        SubmissionOutcome::Accepted
    }
}

#[tokio::test]
async fn same_operation_observes_in_flight_without_second_dispatch() {
    let f = Fixture::new([], []);
    let primary = PausedSender {
        received: Notify::new(),
        release: Notify::new(),
    };
    let service = RequestOtp {
        primary: &primary,
        ..f.service()
    };
    let completed = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        tokio::join!(service.execute(send("09120000001", 1)), async {
            primary.received.notified().await;
            let result = service.execute(send("09120000001", 1)).await.unwrap();
            let id = expect_challenge(result, SendStep::InFlight);
            primary.release.notify_one();
            id
        })
    })
    .await
    .expect("retry must finish while provider is in flight");
    assert_eq!(
        expect_challenge(completed.0.unwrap(), SendStep::EnterCode),
        completed.1
    );
    assert!(f.secondary.captured().is_empty());
    assert_eq!(
        f.store
            .try_read_committed()
            .unwrap()
            .identity
            .challenges
            .len(),
        1
    );
}

#[tokio::test]
async fn uncertain_commit_retry_never_submits_the_code() {
    let f = Fixture::new([], []);
    let uow = f.uow.clone().fail_next_commit_unknown();
    let service = RequestOtp {
        uow: &uow,
        ..f.service()
    };
    assert_eq!(
        service
            .execute(send("09120000001", 1))
            .await
            .unwrap_err()
            .code(),
        ErrorCode::CommitOutcomeUnknown
    );
    expect_challenge(
        service.execute(send("09120000001", 1)).await.unwrap(),
        SendStep::InFlight,
    );
    assert!(f.primary.captured().is_empty());
    assert!(f.secondary.captured().is_empty());
}

#[tokio::test]
async fn both_failed_and_abandon_leave_account_absent_and_origin_available() {
    use SubmissionOutcome::{Rejected, Unavailable};

    let f = Fixture::new([Rejected], [Unavailable]);
    let origins = FakeOriginRepository::new(f.store.clone());
    let origin = OriginRecord {
        key: OperationKey::new([9; 32]),
        browser: BROWSER,
        expires_at: NOW + WINDOW,
        selection: vec![1],
    };
    let mut tx = f.uow.begin(TransactionMode::ReadWrite).await.unwrap();
    origins.put_origin(&mut tx, &origin).await.unwrap();
    f.uow.commit(tx).await.unwrap();
    expect_challenge(
        f.service().execute(send("09120000001", 1)).await.unwrap(),
        SendStep::RetryOrCancel,
    );
    let committed = f.store.try_read_committed().unwrap();
    assert_eq!(committed.identity.origins.get(&origin.key), Some(&origin));
    assert!(committed.identity.dispositions.is_empty());
    assert!(committed.identity.accounts.is_empty());
    assert!(committed.identity.sessions.is_empty());
}
