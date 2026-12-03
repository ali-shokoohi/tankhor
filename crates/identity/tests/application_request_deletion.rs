use admin::{
    domain::settings::{SettingKey, SettingValue},
    ports::settings_repository::{MockSettingsRepository, SettingRecord, SettingVersion},
};
use identity::{
    application::{
        access::CurrentAccount,
        request_deletion::{Confirmation, Disclosure, DisclosureQuote, RequestDeletion},
    },
    ports::{
        AccountRecord, AccountState, AnalyticsEvent, Bearer, EncryptedPhone, MockAccountRepository,
        MockAnalyticsRepository, MockIdentityCrypto, MockOtpRepository, MockSessionRepository,
        OperationKey, PhoneDigest, PhoneRecord, Preferences, SessionDigest, SessionRecord, Tokens,
    },
};
use kernel::{
    ids::{AccountId, DeletionRequestId, UserSessionId},
    locale::{Locale, Theme},
    ports::{
        clock::MockClock,
        id_generator::MockIdGenerator,
        unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
    },
};
use mockall::Sequence;
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

fn account() -> AccountId {
    "019a53a0-0000-7000-8000-000000000049".parse().unwrap()
}

fn session() -> UserSessionId {
    "019a53a0-0000-7000-8000-000000000050".parse().unwrap()
}

fn request() -> DeletionRequestId {
    "019a53a0-0000-7000-8000-000000000051".parse().unwrap()
}

fn setting(revision: u8, days: i128) -> SettingRecord {
    SettingRecord::new(
        SettingVersion::new(
            format!("019a53a0-0000-7000-8000-0000000000{revision:02}")
                .parse()
                .unwrap(),
            SettingKey::AccountRecoveryDays,
            SettingValue::Number(days),
            "019a53a0-0000-7000-8000-000000000052".parse().unwrap(),
            NOW,
        )
        .unwrap(),
    )
}

fn quote() -> DisclosureQuote {
    DisclosureQuote {
        account: account(),
        amount: Tokens(120),
        decision: OperationKey::new([3; 32]),
    }
}

struct Harness {
    uow: MockUnitOfWork,
    accounts: MockAccountRepository,
    sessions: MockSessionRepository,
    otps: MockOtpRepository,
    settings: MockSettingsRepository,
    crypto: MockIdentityCrypto,
    analytics: MockAnalyticsRepository,
    clock: MockClock,
    ids: MockIdGenerator,
    store: StoreId,
}

impl Harness {
    fn new() -> Self {
        Self {
            uow: MockUnitOfWork::new(),
            accounts: MockAccountRepository::new(),
            sessions: MockSessionRepository::new(),
            otps: MockOtpRepository::new(),
            settings: MockSettingsRepository::new(),
            crypto: MockIdentityCrypto::new(),
            analytics: MockAnalyticsRepository::new(),
            clock: MockClock::new(),
            ids: MockIdGenerator::new(),
            store: StoreId::new(),
        }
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
            ids: &self.ids,
            analytics: &self.analytics,
            review_lifetime: Duration::MINUTE,
        }
    }

    fn expect_identity(&mut self, seq: &mut Sequence, mode: TransactionMode, id: UserSessionId) {
        let store = self.store;
        self.uow
            .expect_begin()
            .once()
            .withf(move |m| *m == mode)
            .in_sequence(seq)
            .returning(move |m| Ok(TxHandle::new(store, m, ())));
        self.crypto
            .expect_digest_bearer()
            .once()
            .withf(|b| b.expose() == &[7; 32])
            .in_sequence(seq)
            .return_const(Ok(SessionDigest::new([8; 32])));
        self.sessions
            .expect_find_session()
            .once()
            .withf(move |tx, digest| {
                tx.store_id() == store && *digest == SessionDigest::new([8; 32])
            })
            .in_sequence(seq)
            .returning(move |_, digest| {
                Ok(Some(SessionRecord {
                    id,
                    digest,
                    account: account(),
                    generation: 4,
                    issued_at: NOW - Duration::SECOND,
                    expires_at: NOW + Duration::HOUR,
                    revoked_at: None,
                }))
            });
        self.accounts
            .expect_lock_account()
            .once()
            .withf(move |tx, id| tx.store_id() == store && *id == account())
            .in_sequence(seq)
            .returning(|_, id| {
                Ok(Some(AccountRecord {
                    id,
                    state: AccountState::Active,
                    version: 9,
                    phone_version: 2,
                    generation: 4,
                    preferences: Preferences {
                        locale: Locale::Fa,
                        theme: Theme::System,
                    },
                    phone: PhoneRecord {
                        digest: PhoneDigest::new([9; 32]),
                        encrypted: EncryptedPhone::from_envelope(vec![10; 64]),
                    },
                }))
            });
    }

    fn expect_review(&mut self, seq: &mut Sequence) {
        self.expect_identity(seq, TransactionMode::ReadOnly, session());
        self.settings
            .expect_get()
            .once()
            .withf(|_, key| *key == SettingKey::AccountRecoveryDays)
            .in_sequence(seq)
            .return_const(Ok(Some(setting(1, 30))));
        self.clock
            .expect_now()
            .once()
            .in_sequence(seq)
            .return_const(Ok(NOW));
    }

    fn expect_confirmation(&mut self, seq: &mut Sequence, version: u8, now: OffsetDateTime) {
        self.expect_identity(seq, TransactionMode::ReadWrite, session());
        self.settings
            .expect_lock()
            .once()
            .withf(|_, keys| keys == &[SettingKey::AccountRecoveryDays])
            .in_sequence(seq)
            .return_const(Ok(vec![setting(
                version,
                if version == 1 { 30 } else { 14 },
            )]));
        self.clock
            .expect_now()
            .once()
            .in_sequence(seq)
            .return_const(Ok(now));
    }
}

#[tokio::test]
async fn request_deletion_freezes_the_disclosed_deadline_and_invalidates_all_authority() {
    let mut h = Harness::new();
    let mut seq = Sequence::new();
    h.expect_review(&mut seq);
    let confirmed_at = NOW + Duration::SECOND;
    h.expect_confirmation(&mut seq, 1, confirmed_at);
    h.ids
        .expect_next_deletion_request_id()
        .once()
        .in_sequence(&mut seq)
        .return_const(Ok(request()));
    let operation = OperationKey::new([4; 32]);
    let store = h.store;
    h.accounts
        .expect_freeze_deletion()
        .once()
        .in_sequence(&mut seq)
        .withf(move |tx, frozen, version| {
            tx.store_id() == store
                && frozen.id == request()
                && frozen.account == account()
                && frozen.operation == operation
                && frozen.disclosed == Tokens(120)
                && frozen.setting == setting(1, 30).version().version()
                && frozen.accepted_at == confirmed_at
                && frozen.deadline == NOW + Duration::days(30)
                && *version == 9
        })
        .returning(|_, _, _| Ok(()));
    h.sessions
        .expect_invalidate_sessions()
        .once()
        .in_sequence(&mut seq)
        .withf(move |tx, id, now| {
            tx.store_id() == store && *id == account() && *now == confirmed_at
        })
        .returning(|_, _, _| Ok(()));
    h.otps
        .expect_invalidate_phone_proofs()
        .once()
        .in_sequence(&mut seq)
        .withf(move |tx, id, digest| {
            tx.store_id() == store && *id == account() && *digest == PhoneDigest::new([9; 32])
        })
        .returning(|_, _, _| Ok(()));
    // The confirmed freeze is relayed as §13 telemetry with its disclosed balance,
    // keyed on the confirmation operation inside the same transaction.
    h.analytics
        .expect_record()
        .once()
        .in_sequence(&mut seq)
        .withf(move |tx, key, at, event| {
            tx.store_id() == store
                && *key == operation
                && *at == confirmed_at
                && *event
                    == AnalyticsEvent::AccountDeletionRequested {
                        account: account(),
                        disclosed: Tokens(120),
                    }
        })
        .returning(|_, _, _, _| Ok(()));
    h.uow
        .expect_commit()
        .once()
        .in_sequence(&mut seq)
        .withf(move |tx| tx.store_id() == store)
        .returning(|_| Ok(()));

    let service = h.service();
    let bearer = Bearer::from_bytes([7; 32]);
    let Disclosure::Reviewed(review) = service.review(&bearer, Some(quote())).await.unwrap() else {
        panic!("expected reviewed terms")
    };
    assert_eq!(review.amount(), Tokens(120));
    assert_eq!(review.deadline(), NOW + Duration::days(30));
    assert!(
        matches!(service.confirm(&bearer, &review, Some(quote()), operation, true).await.unwrap(),
        Confirmation::Confirmed(frozen) if frozen.id == request() && frozen.deadline == review.deadline())
    );
}

#[tokio::test]
async fn request_deletion_refuses_cancel_unavailable_and_stale_terms_without_writes() {
    for case in 0..5 {
        let mut h = Harness::new();
        let mut seq = Sequence::new();
        h.expect_review(&mut seq);
        if case >= 2 {
            h.expect_confirmation(
                &mut seq,
                if case == 2 { 2 } else { 1 },
                if case == 4 {
                    NOW + Duration::MINUTE
                } else {
                    NOW
                },
            );
        }
        let service = h.service();
        let bearer = Bearer::from_bytes([7; 32]);
        let Disclosure::Reviewed(review) = service.review(&bearer, Some(quote())).await.unwrap()
        else {
            panic!("expected reviewed terms")
        };
        let current = if case == 1 {
            None
        } else if case == 3 {
            Some(DisclosureQuote {
                decision: OperationKey::new([5; 32]),
                ..quote()
            })
        } else {
            Some(quote())
        };
        let result = service
            .confirm(
                &bearer,
                &review,
                current,
                OperationKey::new([4; 32]),
                case != 0,
            )
            .await
            .unwrap();
        match case {
            0 => assert!(matches!(result, Confirmation::Cancelled)),
            1 => assert!(matches!(result, Confirmation::Unavailable)),
            2 => assert!(
                matches!(result, Confirmation::ReviewAgain(terms) if terms.deadline() == NOW + Duration::days(14))
            ),
            3 | 4 => assert!(matches!(result, Confirmation::ReviewAgain(_))),
            _ => unreachable!(),
        }
    }
}

#[tokio::test]
async fn request_deletion_cannot_use_another_sessions_review() {
    let mut h = Harness::new();
    let mut seq = Sequence::new();
    h.expect_review(&mut seq);
    h.expect_identity(
        &mut seq,
        TransactionMode::ReadWrite,
        "019a53a0-0000-7000-8000-000000000099".parse().unwrap(),
    );
    let service = h.service();
    let bearer = Bearer::from_bytes([7; 32]);
    let Disclosure::Reviewed(review) = service.review(&bearer, Some(quote())).await.unwrap() else {
        panic!("expected reviewed terms")
    };
    assert!(matches!(
        service
            .confirm(
                &bearer,
                &review,
                Some(quote()),
                OperationKey::new([4; 32]),
                true
            )
            .await
            .unwrap(),
        Confirmation::Denied
    ));
}
