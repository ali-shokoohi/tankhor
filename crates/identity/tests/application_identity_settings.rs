//! T067 direct-mock driver: account settings read/update uses only identity ports,
//! authorises through the current session, and never fetches a profile.
use identity::{
    application::{access::CurrentAccount, settings::IdentitySettings},
    ports::{
        AccountRecord, AccountState, Bearer, EncryptedPhone, MockAccountRepository,
        MockIdentityCrypto, MockSessionRepository, PhoneDigest, PhoneRecord, Preferences,
        SessionDigest, SessionRecord,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{AccountId, UserSessionId},
    locale::{Locale, Theme},
    ports::{
        clock::MockClock,
        unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
    },
};
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const DIGEST: SessionDigest = SessionDigest::new([41; 32]);

fn account_id() -> AccountId {
    "019a53a0-0000-7000-8000-000000000041".parse().unwrap()
}

fn session_id() -> UserSessionId {
    "019a53a0-0000-7000-8000-000000000042".parse().unwrap()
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

fn bearer() -> Bearer {
    Bearer::from_bytes([42; 32])
}

struct Harness {
    uow: MockUnitOfWork,
    accounts: MockAccountRepository,
    sessions: MockSessionRepository,
    crypto: MockIdentityCrypto,
    clock: MockClock,
    store: StoreId,
}

impl Harness {
    fn new() -> Self {
        Self {
            uow: MockUnitOfWork::new(),
            accounts: MockAccountRepository::new(),
            sessions: MockSessionRepository::new(),
            crypto: MockIdentityCrypto::new(),
            clock: MockClock::new(),
            store: StoreId::new(),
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

    fn begin(&mut self, seq: &mut mockall::Sequence, mode: TransactionMode) {
        let store = self.store;
        self.uow
            .expect_begin()
            .once()
            .withf(move |actual| *actual == mode)
            .in_sequence(seq)
            .returning(move |actual| Ok(TxHandle::new(store, actual, ())));
    }

    /// Resolve the presented bearer to the live active account (version 1, generation 4).
    fn resolve_live(&mut self, seq: &mut mockall::Sequence) {
        let store = self.store;
        self.crypto
            .expect_digest_bearer()
            .once()
            .withf(|secret| secret.expose() == &[42; 32])
            .in_sequence(seq)
            .return_const(Ok(DIGEST));
        self.sessions
            .expect_find_session()
            .once()
            .withf(move |tx, digest| tx.store_id() == store && *digest == DIGEST)
            .in_sequence(seq)
            .returning(move |_, _| {
                Ok(Some(SessionRecord {
                    id: session_id(),
                    account: account_id(),
                    digest: DIGEST,
                    generation: 4,
                    issued_at: NOW - Duration::SECOND,
                    expires_at: NOW + Duration::MINUTE,
                    revoked_at: None,
                }))
            });
        self.accounts
            .expect_lock_account()
            .once()
            .withf(move |tx, id| tx.store_id() == store && *id == account_id())
            .in_sequence(seq)
            .returning(move |_, _| {
                Ok(Some(AccountRecord {
                    id: account_id(),
                    state: AccountState::Active,
                    generation: 4,
                    phone: PhoneRecord {
                        digest: PhoneDigest::new([43; 32]),
                        encrypted: EncryptedPhone::from_envelope(vec![44; 64]),
                    },
                    preferences: current(),
                    version: 1,
                    phone_version: 1,
                }))
            });
        self.clock
            .expect_now()
            .once()
            .in_sequence(seq)
            .return_const(Ok(NOW));
    }

    /// Bearer that resolves to no live session (`find_session` returns None), so
    /// `lock_account`/`clock` must not be reached and no write may occur.
    fn resolve_missing(&mut self, seq: &mut mockall::Sequence) {
        let store = self.store;
        self.crypto
            .expect_digest_bearer()
            .once()
            .return_const(Ok(DIGEST));
        self.sessions
            .expect_find_session()
            .once()
            .withf(move |tx, digest| tx.store_id() == store && *digest == DIGEST)
            .in_sequence(seq)
            .returning(|_, _| Ok(None));
    }
}

#[tokio::test]
async fn settings_read_round_trips_locale_and_theme_without_a_write() {
    let mut harness = Harness::new();
    let mut seq = mockall::Sequence::new();
    harness.begin(&mut seq, TransactionMode::ReadOnly);
    harness.resolve_live(&mut seq);
    // No update_preferences, no commit: a read cannot mutate.
    harness.accounts.expect_update_preferences().never();
    harness.uow.expect_commit().never();

    let view = harness
        .settings()
        .read(Some(&bearer()))
        .await
        .expect("read");
    assert_eq!(
        view,
        Some(identity::application::access::AccountView {
            account: account_id(),
            preferences: current(),
        })
    );
    // Anonymous read resolves to None without touching any port.
    assert_eq!(harness.settings().read(None).await.unwrap(), None);
}

#[tokio::test]
async fn settings_update_authorises_then_writes_expected_version_and_commits() {
    let mut harness = Harness::new();
    let mut seq = mockall::Sequence::new();
    harness.begin(&mut seq, TransactionMode::ReadWrite);
    harness.resolve_live(&mut seq);
    let store = harness.store;
    harness
        .accounts
        .expect_update_preferences()
        .once()
        .withf(move |tx, id, expected, prefs| {
            tx.store_id() == store && *id == account_id() && *expected == 1 && *prefs == wanted()
        })
        .in_sequence(&mut seq)
        .returning(|_, _, _, _| Ok(()));
    harness
        .uow
        .expect_commit()
        .once()
        .return_const(Ok(()))
        .in_sequence(&mut seq);

    let view = harness
        .settings()
        .update(&bearer(), 1, wanted())
        .await
        .expect("update")
        .expect("authorised");
    assert_eq!(view.account, account_id());
    assert_eq!(view.preferences, wanted());
}

#[tokio::test]
async fn settings_refuse_unauthorised_and_stale_writes_without_commit() {
    // No live session: the update must not reach lock_account/update_preferences/commit.
    {
        let mut harness = Harness::new();
        let mut seq = mockall::Sequence::new();
        harness.begin(&mut seq, TransactionMode::ReadWrite);
        harness.resolve_missing(&mut seq);
        harness.accounts.expect_lock_account().never();
        harness.accounts.expect_update_preferences().never();
        harness.uow.expect_commit().never();
        harness
            .uow
            .expect_rollback()
            .once()
            .return_const(Ok(()))
            .in_sequence(&mut seq);
        assert_eq!(
            harness
                .settings()
                .update(&bearer(), 1, wanted())
                .await
                .unwrap(),
            None
        );
    }
    // Stale version: update_preferences conflicts, the transaction rolls back, no commit.
    {
        let mut harness = Harness::new();
        let mut seq = mockall::Sequence::new();
        harness.begin(&mut seq, TransactionMode::ReadWrite);
        harness.resolve_live(&mut seq);
        harness
            .accounts
            .expect_update_preferences()
            .once()
            .withf(|_tx, _id, expected, _prefs| *expected == 0)
            .in_sequence(&mut seq)
            .returning(|_, _, _, _| Err(DomainError::conflict(ErrorCode::StaleRevision)));
        harness.uow.expect_commit().never();
        harness
            .uow
            .expect_rollback()
            .once()
            .return_const(Ok(()))
            .in_sequence(&mut seq);
        let error = harness
            .settings()
            .update(&bearer(), 0, wanted())
            .await
            .expect_err("stale rejected");
        assert_eq!(error.code(), ErrorCode::StaleRevision);
    }
}
