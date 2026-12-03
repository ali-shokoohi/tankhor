use admin::{
    domain::settings::{SettingKey, SettingValue},
    ports::settings_repository::{SettingVersion, SettingsRepository},
};
use identity::{
    application::{
        access::CurrentAccount,
        request_deletion::{
            Confirmation, Disclosure, DisclosureQuote, RequestDeletion, ReviewedDeletion,
        },
    },
    ports::{
        AccountRecord, AccountRepository, AccountState, Bearer, EncryptedPhone, IdentityCrypto,
        OperationKey, PhoneDigest, PhoneRecord, Preferences, SessionRecord, SessionRepository,
        Tokens,
    },
};
use kernel::{
    error::ErrorCode,
    ids::{AccountId, VersionId},
    locale::{Locale, Theme},
    ports::{
        id_generator::IdGenerator,
        unit_of_work::{TransactionMode, UnitOfWork},
    },
};
use testkit::fakes::{
    clock::FixedClock,
    id_generator::SequenceIdGenerator,
    identity::{
        FakeAccountRepository, FakeAnalyticsRepository, FakeIdentityCrypto, FakeOtpRepository,
        FakeSessionRepository, IdentityWrite,
    },
    settings_repository::FakeSettingsRepository,
    store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const OPERATION: OperationKey = OperationKey::new([27; 32]);

struct Fixture {
    uow: FakeUnitOfWork,
    store: FakeStore,
    clock: FixedClock,
    ids: SequenceIdGenerator,
    crypto: FakeIdentityCrypto,
    analytics: FakeAnalyticsRepository,
    accounts: FakeAccountRepository,
    sessions: FakeSessionRepository,
    otps: FakeOtpRepository,
    settings: FakeSettingsRepository,
    account: AccountId,
    browser_a: Bearer,
    browser_b: Bearer,
}

impl Fixture {
    async fn new() -> Self {
        let store = FakeStore::new();
        let ids = SequenceIdGenerator::new(40);
        let fixture = Self {
            uow: FakeUnitOfWork::new(store.clone()),
            clock: FixedClock::new(NOW),
            account: ids.next_account_id().await.unwrap(),
            ids,
            crypto: FakeIdentityCrypto::default(),
            analytics: FakeAnalyticsRepository::new(store.clone()),
            accounts: FakeAccountRepository::new(store.clone()),
            sessions: FakeSessionRepository::new(store.clone()),
            otps: FakeOtpRepository::new(store.clone()),
            settings: FakeSettingsRepository::new(store.clone()),
            store,
            browser_a: Bearer::from_bytes([10; 32]),
            browser_b: Bearer::from_bytes([11; 32]),
        };
        let mut tx = fixture.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        fixture
            .accounts
            .resolve_verified_phone(
                &mut tx,
                &AccountRecord {
                    id: fixture.account,
                    state: AccountState::Active,
                    generation: 3,
                    version: 1,
                    phone_version: 1,
                    phone: PhoneRecord {
                        digest: PhoneDigest::new([12; 32]),
                        encrypted: EncryptedPhone::from_envelope(vec![13; 64]),
                    },
                    preferences: Preferences {
                        locale: Locale::Fa,
                        theme: Theme::Dark,
                    },
                },
            )
            .await
            .unwrap();
        for cookie in [&fixture.browser_a, &fixture.browser_b] {
            fixture
                .sessions
                .insert_session(
                    &mut tx,
                    &SessionRecord {
                        id: fixture.ids.next_user_session_id().await.unwrap(),
                        account: fixture.account,
                        digest: fixture.crypto.digest_bearer(cookie).await.unwrap(),
                        generation: 3,
                        issued_at: NOW,
                        expires_at: NOW + Duration::days(40),
                        revoked_at: None,
                    },
                )
                .await
                .unwrap();
        }
        fixture
            .settings
            .seed(&mut tx, vec![version(30, "000000000030")])
            .await
            .unwrap();
        fixture.uow.commit(tx).await.unwrap();
        fixture
    }

    fn service(&self) -> RequestDeletion<'_> {
        RequestDeletion {
            access: CurrentAccount {
                uow: &self.uow,
                accounts: &self.accounts,
                sessions: &self.sessions,
                clock: &self.clock,
                crypto: &self.crypto,
            },
            settings: &self.settings,
            otps: &self.otps,
            analytics: &self.analytics,
            ids: &self.ids,
            review_lifetime: Duration::minutes(5),
        }
    }

    fn quote(&self) -> DisclosureQuote {
        DisclosureQuote {
            account: self.account,
            amount: Tokens(120),
            decision: OperationKey::new([23; 32]),
        }
    }

    async fn review(&self, browser: &Bearer) -> ReviewedDeletion {
        let Disclosure::Reviewed(terms) = self
            .service()
            .review(browser, Some(self.quote()))
            .await
            .unwrap()
        else {
            panic!("disclosure unavailable in fixture")
        };
        terms
    }

    async fn publish_shorter(&self) {
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        let version = version(14, "000000000014");
        let id = version.version();
        self.settings
            .append_version(&mut tx, version)
            .await
            .unwrap();
        self.settings
            .set_live(
                &mut tx,
                SettingKey::AccountRecoveryDays,
                Some(setting_id("000000000030")),
                id,
            )
            .await
            .unwrap();
        self.uow.commit(tx).await.unwrap();
    }

    async fn assert_active(&self) {
        let state = self.store.try_read_committed().unwrap().identity;
        assert_eq!(state.accounts[&self.account].state, AccountState::Active);
        assert_eq!(state.accounts[&self.account].generation, 3);
        assert!(state.pending.is_empty());
        assert!(state.sessions.values().all(|s| s.revoked_at.is_none()));
        for browser in [&self.browser_a, &self.browser_b] {
            assert_eq!(
                self.service()
                    .access
                    .execute(Some(browser))
                    .await
                    .unwrap()
                    .unwrap()
                    .account,
                self.account
            );
        }
    }
}

fn setting_id(suffix: &str) -> VersionId {
    format!("019a53a0-0000-7000-8000-{suffix}").parse().unwrap()
}

fn version(days: i128, suffix: &str) -> SettingVersion {
    SettingVersion::new(
        setting_id(suffix),
        SettingKey::AccountRecoveryDays,
        SettingValue::Number(days),
        "019a53a0-0000-7000-8000-000000000050".parse().unwrap(),
        NOW,
    )
    .unwrap()
}

#[tokio::test]
async fn unavailable_wallet_blocks_confirmation_without_revocation() {
    let f = Fixture::new().await;
    let service = f.service();
    assert!(matches!(
        service.review(&f.browser_a, None).await.unwrap(),
        Disclosure::Unavailable
    ));
    let terms = f.review(&f.browser_a).await;
    assert_eq!(terms.amount(), Tokens(120));
    assert_eq!(terms.deadline(), NOW + Duration::days(30));
    assert!(matches!(
        service
            .confirm(&f.browser_a, &terms, None, OPERATION, true)
            .await
            .unwrap(),
        Confirmation::Unavailable
    ));
    assert!(matches!(
        service
            .confirm(&f.browser_a, &terms, Some(f.quote()), OPERATION, false)
            .await
            .unwrap(),
        Confirmation::Cancelled
    ));
    f.assert_active().await;
}

#[tokio::test]
async fn changed_quote_and_policy_require_redisplay_and_explicit_reconfirmation() {
    let f = Fixture::new().await;
    let service = f.service();
    let original = f.review(&f.browser_a).await;
    let new_quote = DisclosureQuote {
        amount: Tokens(121),
        decision: OperationKey::new([24; 32]),
        ..f.quote()
    };
    let Confirmation::ReviewAgain(redisplayed) = service
        .confirm(&f.browser_a, &original, Some(new_quote), OPERATION, true)
        .await
        .unwrap()
    else {
        panic!("changed quote must be redisplayed")
    };
    assert_eq!(redisplayed.amount(), Tokens(121));
    f.assert_active().await;
    f.publish_shorter().await;
    let Confirmation::ReviewAgain(shorter) = service
        .confirm(&f.browser_a, &redisplayed, Some(new_quote), OPERATION, true)
        .await
        .unwrap()
    else {
        panic!("changed policy must be redisplayed")
    };
    assert_eq!(shorter.deadline(), NOW + Duration::days(14));
    f.assert_active().await;
    assert!(
        matches!(service.confirm(&f.browser_a, &shorter, Some(new_quote), OPERATION, true).await.unwrap(), Confirmation::Confirmed(r) if r.deadline == shorter.deadline() && r.disclosed == Tokens(121))
    );
}

#[tokio::test]
async fn competing_confirmations_keep_one_deadline_after_later_publication() {
    let f = Fixture::new().await;
    let service = f.service();
    let a = f.review(&f.browser_a).await;
    let b = f.review(&f.browser_b).await;
    let (result_a, result_b) = tokio::join!(
        service.confirm(&f.browser_a, &a, Some(f.quote()), OPERATION, true),
        service.confirm(
            &f.browser_b,
            &b,
            Some(f.quote()),
            OperationKey::new([28; 32]),
            true
        )
    );
    let results = [result_a.unwrap(), result_b.unwrap()];
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Confirmation::Confirmed(_)))
            .count(),
        1
    );
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Confirmation::Denied))
            .count(),
        1
    );
    f.publish_shorter().await;
    let state = f.store.try_read_committed().unwrap().identity;
    assert_eq!(state.pending.len(), 1);
    assert_eq!(
        state.pending.values().next().unwrap().deadline,
        NOW + Duration::days(30)
    );
    assert_eq!(state.accounts[&f.account].generation, 4);
    assert!(state.sessions.values().all(|s| s.revoked_at.is_some()));
}

#[tokio::test]
async fn invalidation_failure_rolls_back_and_lost_ack_retry_never_restarts_deadline() {
    let mut f = Fixture::new().await;
    let terms = f.review(&f.browser_a).await;
    f.store.fail_identity_write(IdentityWrite::InvalidateProofs);
    assert!(
        f.service()
            .confirm(&f.browser_a, &terms, Some(f.quote()), OPERATION, true)
            .await
            .is_err()
    );
    f.assert_active().await;
    f.uow = f.uow.fail_next_commit_unknown();
    assert_eq!(
        f.service()
            .confirm(&f.browser_a, &terms, Some(f.quote()), OPERATION, true)
            .await
            .err()
            .unwrap()
            .code(),
        ErrorCode::CommitOutcomeUnknown
    );
    let original = f
        .store
        .try_read_committed()
        .unwrap()
        .identity
        .pending
        .values()
        .next()
        .unwrap()
        .clone();
    f.clock.set(NOW + Duration::SECOND);
    assert!(
        matches!(f.service().confirm(&f.browser_a, &terms, Some(f.quote()), OPERATION, true).await.unwrap(), Confirmation::Confirmed(r) if r == original)
    );
    assert!(matches!(
        f.service()
            .confirm(&f.browser_b, &terms, Some(f.quote()), OPERATION, true)
            .await
            .unwrap(),
        Confirmation::Denied
    ));
    assert_eq!(
        f.store.try_read_committed().unwrap().identity.pending.len(),
        1
    );
}
