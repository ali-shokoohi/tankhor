use identity::{
    application::finalise_deletion::FinaliseDeletion,
    ports::{
        AccountRecord, AccountRepository as _, AccountState, EncryptedPhone, FrozenDeletion,
        OperationKey, PhoneDigest, PhoneRecord, Preferences, Tokens,
    },
};
use kernel::{
    locale::{Locale, Theme},
    ports::unit_of_work::{TransactionMode, UnitOfWork as _},
};
use testkit::fakes::{
    clock::FixedClock,
    identity::{FakeAccountRepository, FakeIdentityAuditRepository, IdentityWrite},
    store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};
use time::{Duration, OffsetDateTime};
use worker::identity_sweep::IdentitySweep;

/// # Panics
/// Panics if the synthetic account cannot be set up in the fixture store.
pub async fn seed_pending(store: &FakeStore, n: u8, deadline: OffsetDateTime) -> FrozenDeletion {
    let id = |tail: u16| format!("019a53a0-0000-7000-8000-{tail:012x}");
    let account = AccountRecord {
        id: id(u16::from(n)).parse().unwrap(),
        phone: PhoneRecord {
            digest: PhoneDigest::new([n; 32]),
            encrypted: EncryptedPhone::from_envelope(vec![n]),
        },
        state: AccountState::Active,
        generation: 1,
        phone_version: 1,
        version: 1,
        preferences: Preferences {
            locale: Locale::En,
            theme: Theme::Light,
        },
    };
    let terms = FrozenDeletion {
        id: id(u16::from(n) + 300).parse().unwrap(),
        account: account.id,
        operation: OperationKey::new([n; 32]),
        accepted_at: deadline - Duration::days(30),
        deadline,
        setting: id(500).parse().unwrap(),
        disclosed: Tokens(120),
    };
    let uow = FakeUnitOfWork::new(store.clone());
    let repo = FakeAccountRepository::new(store.clone());
    let mut tx = uow.begin(TransactionMode::ReadWrite).await.unwrap();
    repo.resolve_verified_phone(&mut tx, &account)
        .await
        .unwrap();
    repo.freeze_deletion(&mut tx, &terms, account.version)
        .await
        .unwrap();
    uow.commit(tx).await.unwrap();
    terms
}

#[tokio::test]
async fn sweep_bounds_each_iteration_retries_and_honours_shutdown() {
    let now = OffsetDateTime::UNIX_EPOCH;
    let store = FakeStore::new();
    let due = seed_pending(&store, 1, now).await;
    let next = seed_pending(&store, 2, now).await;
    let future = seed_pending(&store, 3, now + Duration::DAY).await;
    let uow = FakeUnitOfWork::new(store.clone());
    let accounts = FakeAccountRepository::new(store.clone());
    let audit = FakeIdentityAuditRepository::new(store.clone());
    let clock = FixedClock::new(now);
    let sweep = IdentitySweep::new(
        FinaliseDeletion {
            uow: &uow,
            accounts: &accounts,
            audit: &audit,
            clock: &clock,
        },
        1.try_into().unwrap(),
    );
    store.fail_identity_write(IdentityWrite::Audit);
    assert!(sweep.run_once(|| false).await.is_err());
    assert_eq!(
        store.try_read_committed().unwrap().identity.pending.len(),
        3
    );
    assert_eq!(sweep.run_once(|| false).await.unwrap(), 1);
    let snapshot = store.try_read_committed().unwrap();
    assert!(!snapshot.identity.accounts.contains_key(&due.account));
    assert!(snapshot.identity.accounts.contains_key(&next.account));
    assert_eq!(sweep.run_once(|| true).await.unwrap(), 0);
    assert!(
        store
            .try_read_committed()
            .unwrap()
            .identity
            .accounts
            .contains_key(&next.account)
    );
    assert_eq!(sweep.run_once(|| false).await.unwrap(), 1);
    assert_eq!(sweep.run_once(|| false).await.unwrap(), 0);
    let snapshot = store.try_read_committed().unwrap();
    assert!(snapshot.identity.accounts.contains_key(&future.account));
    assert_eq!(snapshot.identity.audit.len(), 2);
}
