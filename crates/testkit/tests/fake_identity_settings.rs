//! T067: drive the account settings service on one shared `FakeStore`.
//! The service module `identity::application::settings` does not exist until T069, so this
//! driver is registered and produces an intended compile-only RED (zero executed bodies).
use std::net::{IpAddr, Ipv4Addr};

use identity::{
    application::{
        access::{AccountView, CurrentAccount},
        request_otp::{RequestOtp, SendRequest, SendResult},
        settings::IdentitySettings,
        verify_otp::{VerifyInput, VerifyOtp, VerifyResult},
    },
    domain::{
        origin::{AccountSection, Intent, Origin, PriorSelection},
        otp::OtpPolicy,
    },
    ports::{
        AccountRecord, Bearer, BindingDigest, IdentityCrypto, OperationKey, OriginClaims,
        OriginRecord, OriginRepository, Preferences, RatePolicy, SubmissionOutcome,
    },
};
use kernel::{
    ids::AccountId,
    locale::{Locale, Theme},
    ports::unit_of_work::{TransactionMode, UnitOfWork},
};
use testkit::fakes::{
    clock::FixedClock,
    id_generator::SequenceIdGenerator,
    identity::{
        FakeAccountRepository, FakeAnalyticsRepository, FakeIdentityCrypto, FakeIdentitySmsSender,
        FakeOriginRepository, FakeOtpRepository, FakeRateLimiter, FakeSessionRepository,
        IdentityState,
    },
    store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const TTL: Duration = Duration::minutes(2);
const PHONE: &str = "09120001001";
const NET_A: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn limits(phone_limit: u32, network_limit: u32) -> RatePolicy {
    RatePolicy {
        phone_limit: phone_limit.try_into().unwrap(),
        network_limit: network_limit.try_into().unwrap(),
        window: Duration::minutes(4),
    }
}

fn current() -> Preferences {
    Preferences {
        locale: Locale::Fa,
        theme: Theme::System,
    }
}

fn wanted() -> Preferences {
    Preferences {
        locale: Locale::En,
        theme: Theme::Dark,
    }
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
}

impl Fixture {
    fn new() -> Self {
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
            origins: FakeOriginRepository::new(store.clone()),
            sessions: FakeSessionRepository::new(store.clone()),
            sms: FakeIdentitySmsSender::scripted([SubmissionOutcome::Accepted; 8]),
            store,
        }
    }

    fn settings(&self) -> IdentitySettings<'_> {
        IdentitySettings {
            access: CurrentAccount {
                uow: &self.uow,
                accounts: &self.accounts,
                sessions: &self.sessions,
                clock: &self.clock,
                crypto: &self.crypto,
            },
        }
    }

    fn committed(&self) -> IdentityState {
        self.store.try_read_committed().unwrap().identity
    }

    fn record(&self, account: AccountId) -> AccountRecord {
        self.committed().accounts.get(&account).unwrap().clone()
    }

    /// Create one account and one live session through the real sign-in services, returning
    /// both the account id and the freshly issued bearer the settings service authenticates.
    async fn bootstrap(&self) -> (AccountId, Bearer) {
        let browser = BindingDigest::new([1; 32]);
        let operation = OperationKey::new([1; 32]);
        let origin_key = OperationKey::new([81; 32]);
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
        let request = RequestOtp {
            uow: &self.uow,
            analytics: &self.analytics,
            accounts: &self.accounts,
            otps: &self.otps,
            rates: &self.rates,
            clock: &self.clock,
            ids: &self.ids,
            crypto: &self.crypto,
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
        };
        let SendResult::Challenge { id: challenge, .. } = request
            .execute(SendRequest {
                phone: PHONE,
                browser,
                operation,
                network: NET_A,
            })
            .await
            .unwrap()
        else {
            panic!("expected a challenge")
        };
        let digits = *self.sms.captured().last().unwrap().code.expose();
        let verify = VerifyOtp {
            uow: &self.uow,
            analytics: &self.analytics,
            accounts: &self.accounts,
            otps: &self.otps,
            sessions: &self.sessions,
            origins: &self.origins,
            rates: &self.rates,
            clock: &self.clock,
            ids: &self.ids,
            crypto: &self.crypto,
            rate: limits(8, 8),
            session_lifetime: Duration::days(2),
        };
        let VerifyResult::Authenticated { bearer, .. } = verify
            .execute(VerifyInput {
                phone: PHONE,
                code: std::str::from_utf8(&digits).unwrap(),
                browser,
                network: NET_A,
                challenge,
                operation: OperationKey::new([2; 32]),
                origin: &origin,
            })
            .await
            .unwrap()
        else {
            panic!("expected a successful sign-in")
        };
        let account = *self.committed().accounts.keys().next().unwrap();
        (account, bearer)
    }
}

#[tokio::test]
async fn settings_round_trip_authorised_account_without_profile_and_bumps_version() {
    let f = Fixture::new();
    let (account, bearer) = f.bootstrap().await;
    assert_eq!(
        f.settings().read(Some(&bearer)).await.unwrap(),
        Some(AccountView {
            account,
            preferences: current()
        })
    );
    assert_eq!(f.settings().read(None).await.unwrap(), None);
    let version = f.record(account).version;
    let updated = f
        .settings()
        .update(&bearer, version, wanted())
        .await
        .unwrap()
        .expect("authorised update");
    assert_eq!(
        updated,
        AccountView {
            account,
            preferences: wanted()
        }
    );
    let after = f.record(account);
    assert_eq!(after.preferences, wanted());
    assert!(
        after.version > version,
        "the committed account version must increase"
    );
    assert_eq!(
        f.settings().read(Some(&bearer)).await.unwrap(),
        Some(AccountView {
            account,
            preferences: wanted()
        })
    );
}

#[tokio::test]
async fn stale_update_rolls_back_without_changing_state() {
    let f = Fixture::new();
    let (account, bearer) = f.bootstrap().await;
    let version = f.record(account).version;
    f.settings()
        .update(&bearer, version, wanted())
        .await
        .unwrap()
        .expect("first update");
    let settled = f.record(account);
    // Replay the now-stale expected version: must be refused and leave committed state intact.
    let err = f
        .settings()
        .update(
            &bearer,
            version,
            Preferences {
                locale: Locale::Fa,
                theme: Theme::Light,
            },
        )
        .await
        .expect_err("a stale version must be refused");
    assert_eq!(err.code(), kernel::error::ErrorCode::StaleRevision);
    let unchanged = f.record(account);
    assert_eq!(unchanged.preferences, settled.preferences);
    assert_eq!(unchanged.version, settled.version);
}

#[tokio::test]
async fn unauthorised_bearer_is_denied_without_a_write() {
    let f = Fixture::new();
    let (account, _) = f.bootstrap().await;
    let before = f.record(account);
    let stranger = Bearer::from_bytes([9; 32]);
    assert_eq!(
        f.settings()
            .update(&stranger, before.version, wanted())
            .await
            .unwrap(),
        None
    );
    assert_eq!(f.record(account), before);
}
