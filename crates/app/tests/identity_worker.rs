use app::worker::compose_fake_worker;
use identity::ports::{
    AccountRecord, AccountRepository as _, AccountState, EncryptedPhone, FrozenDeletion,
    OperationKey, PhoneDigest, PhoneRecord, Preferences, Tokens,
};
use kernel::{
    locale::{Locale, Theme},
    ports::unit_of_work::{TransactionMode, UnitOfWork as _},
};
use testkit::fakes::{
    identity::{FakeAccountRepository, IdentityWrite},
    unit_of_work::FakeUnitOfWork,
};
use time::{Duration, macros::datetime};

#[tokio::test]
async fn composed_worker_retries_due_identity_without_rewriting_disposition() {
    let worker = compose_fake_worker().unwrap();
    let store = worker.store();
    let uow = FakeUnitOfWork::new(store.clone());
    let accounts = FakeAccountRepository::new(store.clone());
    let account = AccountRecord {
        id: "019a53a0-0000-7000-8000-000000000001".parse().unwrap(),
        phone: PhoneRecord {
            digest: PhoneDigest::new([1; 32]),
            encrypted: EncryptedPhone::from_envelope(vec![1]),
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
    let deadline = datetime!(2026-01-01 00:00 UTC);
    let request = FrozenDeletion {
        id: "019a53a0-0000-7000-8000-000000000002".parse().unwrap(),
        account: account.id,
        operation: OperationKey::new([5; 32]),
        accepted_at: deadline - Duration::days(30),
        deadline,
        setting: "019a53a0-0000-7000-8000-000000000003".parse().unwrap(),
        disclosed: Tokens(120),
    };
    let mut tx = uow.begin(TransactionMode::ReadWrite).await.unwrap();
    accounts
        .resolve_verified_phone(&mut tx, &account)
        .await
        .unwrap();
    accounts
        .freeze_deletion(&mut tx, &request, account.version)
        .await
        .unwrap();
    uow.commit(tx).await.unwrap();

    store.fail_identity_write(IdentityWrite::Audit);
    assert!(
        worker.run_once().await.is_err(),
        "the composed worker must invoke identity finalisation"
    );
    assert!(
        store
            .try_read_committed()
            .unwrap()
            .identity
            .accounts
            .contains_key(&account.id)
    );
    worker.run_once().await.unwrap();
    worker.run_once().await.unwrap();
    let state = store.try_read_committed().unwrap().identity;
    assert!(!state.accounts.contains_key(&account.id));
    assert_eq!(state.erased.len(), 1);
    assert_eq!(state.audit.len(), 1);
    worker.close().await;
}
