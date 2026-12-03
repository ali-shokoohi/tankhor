use std::{
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
};

use identity::{
    application::{
        request_otp::{SendRequest, SendResult},
        services::IdentityServices,
        signout::SignOut,
        verify_otp::{VerifyInput, VerifyResult},
    },
    domain::{
        origin::{AccountSection, Intent, Origin, PriorSelection},
        otp::OtpPolicy,
    },
    ports::{AccountState, Bearer, BindingDigest, OperationKey, RatePolicy, SubmissionOutcome},
};
use kernel::{
    ids::AccountId,
    locale::{Locale, Theme},
    ports::unit_of_work::TransactionMode,
};
use testkit::fakes::{
    clock::FixedClock,
    id_generator::SequenceIdGenerator,
    identity::{
        FakeAccountRepository, FakeAnalyticsRepository, FakeIdentityAuditRepository,
        FakeIdentityCrypto, FakeIdentitySmsSender, FakeOriginRepository, FakeOtpRepository,
        FakeRateLimiter, FakeSessionRepository, IdentityWrite,
    },
    store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const PHONE: &str = "09120001001";
const NETWORK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const SESSION_TTL: Duration = Duration::hours(1);

struct Fixture {
    services: IdentityServices,
    clock: Arc<FixedClock>,
    sms: Arc<FakeIdentitySmsSender>,
    store: FakeStore,
}

impl Fixture {
    fn new() -> Self {
        let store = FakeStore::new();
        let clock = Arc::new(FixedClock::new(NOW));
        let sms = Arc::new(FakeIdentitySmsSender::scripted(
            [SubmissionOutcome::Accepted; 2],
        ));
        let rate = RatePolicy {
            phone_limit: 5.try_into().unwrap(),
            network_limit: 5.try_into().unwrap(),
            window: Duration::minutes(5),
        };
        let services = IdentityServices {
            uow: Arc::new(FakeUnitOfWork::new(store.clone())),
            accounts: Arc::new(FakeAccountRepository::new(store.clone())),
            sessions: Arc::new(FakeSessionRepository::new(store.clone())),
            otps: Arc::new(FakeOtpRepository::new(store.clone())),
            origins: Arc::new(FakeOriginRepository::new(store.clone())),
            rates: Arc::new(FakeRateLimiter::new(store.clone())),
            ids: Arc::new(SequenceIdGenerator::new(1)),
            clock: clock.clone(),
            crypto: Arc::new(FakeIdentityCrypto::default()),
            audit: Arc::new(FakeIdentityAuditRepository::new(store.clone())),
            analytics: Arc::new(FakeAnalyticsRepository::new(store.clone())),
            primary: sms.clone(),
            secondary: sms.clone(),
            otp_policy: OtpPolicy::new(
                Duration::minutes(2),
                Duration::SECOND,
                3.try_into().unwrap(),
                rate,
                rate,
            )
            .unwrap(),
            session_lifetime: SESSION_TTL,
            origin_lifetime: Duration::minutes(3),
            proof_lifetime: Duration::minutes(10),
            approval_lifetime: Duration::hours(24),
        };
        Self {
            services,
            clock,
            sms,
            store,
        }
    }

    async fn sign_in(&self, browser: u8, at: OffsetDateTime) -> (AccountId, Bearer) {
        self.clock.set(at);
        let binding = BindingDigest::new([browser; 32]);
        let origin = self
            .services
            .origins()
            .capture(
                binding,
                &Origin::new(
                    PriorSelection::SafeExit,
                    Intent::Account(AccountSection::Account),
                ),
                self.services.origin_lifetime,
            )
            .await
            .unwrap();
        let SendResult::Challenge { id, .. } = self
            .services
            .request_otp()
            .execute(SendRequest {
                phone: PHONE,
                browser: binding,
                operation: OperationKey::new([browser; 32]),
                network: NETWORK,
            })
            .await
            .unwrap()
        else {
            panic!("expected issued challenge")
        };
        let messages = self.sms.captured();
        let message = messages.last().unwrap();
        assert_eq!(message.challenge, id);
        let VerifyResult::Authenticated {
            account, bearer, ..
        } = self
            .services
            .verify_otp()
            .execute(VerifyInput {
                phone: PHONE,
                code: std::str::from_utf8(message.code.expose()).unwrap(),
                browser: binding,
                network: NETWORK,
                challenge: id,
                operation: OperationKey::new([browser + 8; 32]),
                origin: &origin,
            })
            .await
            .unwrap()
        else {
            panic!("expected successful authentication")
        };
        (account, bearer)
    }
}

#[tokio::test]
async fn second_device_signin_keeps_first_active() {
    let fixture = Fixture::new();
    let (a, cookie_a) = fixture.sign_in(1, NOW).await;
    let access = fixture.services.access();
    assert_eq!(
        access
            .execute(Some(&cookie_a))
            .await
            .unwrap()
            .unwrap()
            .account,
        a
    );
    let (b, cookie_b) = fixture.sign_in(2, NOW + Duration::SECOND).await;
    assert_eq!(a, b);
    for cookie in [&cookie_a, &cookie_b] {
        assert_eq!(
            access.execute(Some(cookie)).await.unwrap().unwrap().account,
            a
        );
    }
    let before = fixture.store.try_read_committed().unwrap().identity;
    assert_eq!(before.sessions.len(), 2);

    let signout = SignOut {
        access: fixture.services.access(),
    };
    assert!(signout.execute(&cookie_a).await.unwrap());
    assert!(!signout.execute(&cookie_a).await.unwrap());
    assert!(access.execute(Some(&cookie_a)).await.unwrap().is_none());
    assert_eq!(
        access
            .execute(Some(&cookie_b))
            .await
            .unwrap()
            .unwrap()
            .account,
        b
    );
    let after = fixture.store.try_read_committed().unwrap().identity;
    assert_eq!(
        after
            .sessions
            .values()
            .filter(|session| session.revoked_at.is_some())
            .count(),
        1
    );
    assert_eq!(
        before.accounts[&a].generation,
        after.accounts[&a].generation
    );
}

#[tokio::test]
async fn failed_revocation_rolls_back_and_exact_expiry_denies() {
    let fixture = Fixture::new();
    let (_, cookie) = fixture.sign_in(1, NOW).await;
    let signout = SignOut {
        access: fixture.services.access(),
    };
    fixture
        .store
        .fail_identity_write(IdentityWrite::RevokeSession);
    assert!(signout.execute(&cookie).await.is_err());
    let access = fixture.services.access();
    assert!(access.execute(Some(&cookie)).await.unwrap().is_some());
    fixture.clock.set(NOW + SESSION_TTL);
    assert!(access.execute(Some(&cookie)).await.unwrap().is_none());
    assert!(!signout.execute(&cookie).await.unwrap());
    let state = fixture.store.try_read_committed().unwrap().identity;
    assert!(
        state
            .sessions
            .values()
            .all(|session| session.revoked_at.is_none())
    );
}

#[tokio::test]
async fn protected_write_rechecks_authority_after_competing_state_change() {
    let fixture = Fixture::new();
    let (account, cookie) = fixture.sign_in(1, NOW).await;
    let access = fixture.services.access();
    let previous_read = access.execute(Some(&cookie)).await.unwrap().unwrap();
    let uow = &fixture.services.uow;
    let blocker = uow.begin(TransactionMode::ReadWrite).await.unwrap();
    let protected = async {
        let mut tx = uow.begin(TransactionMode::ReadWrite).await.unwrap();
        // In the protected mutation, do not use the account granted by the prior read.
        let result = access.authorize_mutation(&mut tx, &cookie).await.unwrap();
        if let Some(view) = result {
            fixture
                .store
                .with_write(&mut tx, |state| {
                    state
                        .identity
                        .accounts
                        .get_mut(&view.account)
                        .unwrap()
                        .preferences
                        .theme = Theme::Light;
                    Ok(())
                })
                .unwrap();
            uow.commit(tx).await.unwrap();
        } else {
            uow.rollback(tx).await.unwrap();
        }
        result
    };
    let state_change = async {
        let mut tx = blocker;
        fixture
            .store
            .with_write(&mut tx, |state| {
                state.identity.accounts.get_mut(&account).unwrap().state = AccountState::Blocked;
                Ok(())
            })
            .unwrap();
        uow.commit(tx).await.unwrap();
    };
    let (decision, ()) = tokio::join!(biased; protected, state_change);
    assert!(decision.is_none());
    let state = fixture.store.try_read_committed().unwrap().identity;
    assert_eq!(
        state.accounts[&account].preferences,
        previous_read.preferences
    );
    assert_eq!(state.accounts[&account].preferences.locale, Locale::Fa);
}
