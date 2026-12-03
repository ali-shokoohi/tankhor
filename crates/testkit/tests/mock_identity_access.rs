use identity::{
    application::{access::CurrentAccount, signout::SignOut},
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

    fn access(&self) -> CurrentAccount<'_> {
        CurrentAccount {
            uow: &self.uow,
            accounts: &self.accounts,
            sessions: &self.sessions,
            clock: &self.clock,
            crypto: &self.crypto,
        }
    }

    fn expect_access(
        &mut self,
        seq: &mut mockall::Sequence,
        mode: TransactionMode,
        state: AccountState,
        generation: u64,
        expires_at: OffsetDateTime,
        revoked_at: Option<OffsetDateTime>,
    ) {
        let store = self.store;
        self.uow
            .expect_begin()
            .once()
            .withf(move |actual| *actual == mode)
            .in_sequence(seq)
            .returning(move |actual| Ok(TxHandle::new(store, actual, ())));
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
                    expires_at,
                    revoked_at,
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
                    state,
                    generation,
                    phone: PhoneRecord {
                        digest: PhoneDigest::new([43; 32]),
                        encrypted: EncryptedPhone::from_envelope(vec![44; 64]),
                    },
                    preferences: Preferences {
                        locale: Locale::Fa,
                        theme: Theme::System,
                    },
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
}

#[tokio::test]
async fn current_account_rechecks_state_epoch_expiry_and_revocation() {
    assert!(
        Harness::new()
            .access()
            .execute(None)
            .await
            .unwrap()
            .is_none()
    );
    for (state, generation, expires, revoked, allowed) in [
        (AccountState::Active, 4, NOW + Duration::SECOND, None, true),
        (AccountState::Active, 4, NOW, None, false),
        (AccountState::Active, 5, NOW + Duration::SECOND, None, false),
        (
            AccountState::Active,
            4,
            NOW + Duration::SECOND,
            Some(NOW),
            false,
        ),
        (
            AccountState::Blocked,
            4,
            NOW + Duration::SECOND,
            None,
            false,
        ),
    ] {
        let mut harness = Harness::new();
        harness.expect_access(
            &mut mockall::Sequence::new(),
            TransactionMode::ReadOnly,
            state,
            generation,
            expires,
            revoked,
        );
        let result = harness
            .access()
            .execute(Some(&Bearer::from_bytes([42; 32])))
            .await
            .unwrap();
        assert_eq!(result.map(|view| view.account), allowed.then(account_id));
    }
}

#[tokio::test]
async fn signout_revokes_only_presented_session_and_requires_known_commit() {
    for known_commit in [true, false] {
        let mut harness = Harness::new();
        let mut seq = mockall::Sequence::new();
        harness.expect_access(
            &mut seq,
            TransactionMode::ReadWrite,
            AccountState::Active,
            4,
            NOW + Duration::SECOND,
            None,
        );
        let store = harness.store;
        harness
            .sessions
            .expect_revoke_session()
            .once()
            .in_sequence(&mut seq)
            .withf(move |tx, id, now| tx.store_id() == store && *id == session_id() && *now == NOW)
            .return_const(Ok(()));
        harness
            .uow
            .expect_commit()
            .once()
            .in_sequence(&mut seq)
            .withf(move |tx| tx.store_id() == store && tx.mode() == TransactionMode::ReadWrite)
            .returning(move |_| {
                if known_commit {
                    Ok(())
                } else {
                    Err(DomainError::unknown_commit(ErrorCode::CommitOutcomeUnknown))
                }
            });
        let result = SignOut {
            access: harness.access(),
        }
        .execute(&Bearer::from_bytes([42; 32]))
        .await;
        if known_commit {
            assert!(result.unwrap());
        } else {
            assert_eq!(result.unwrap_err().code(), ErrorCode::CommitOutcomeUnknown);
        }
    }
}

#[tokio::test]
async fn stale_session_cannot_signout_or_claim_a_revocation() {
    let mut harness = Harness::new();
    let mut seq = mockall::Sequence::new();
    harness.expect_access(
        &mut seq,
        TransactionMode::ReadWrite,
        AccountState::Active,
        5,
        NOW + Duration::SECOND,
        None,
    );
    harness
        .uow
        .expect_rollback()
        .once()
        .in_sequence(&mut seq)
        .return_const(Ok(()));
    assert!(
        !SignOut {
            access: harness.access()
        }
        .execute(&Bearer::from_bytes([42; 32]))
        .await
        .unwrap()
    );
}
