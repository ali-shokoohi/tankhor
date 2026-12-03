use testkit::{
    contracts::identity_records::{
        account_repository_contract, identity_session_repository_contract, otp_repository_contract,
    },
    fakes::{
        identity::{FakeAccountRepository, FakeOtpRepository, FakeSessionRepository},
        store::FakeStore,
        unit_of_work::FakeUnitOfWork,
    },
};

#[tokio::test]
async fn account_repository_contract_on_fake() {
    let store = FakeStore::new();
    let foreign = FakeUnitOfWork::new(FakeStore::new());
    account_repository_contract(
        &FakeUnitOfWork::new(store.clone()),
        &foreign,
        &FakeAccountRepository::new(store.clone()),
        |id, state| {
            let store = store.clone();
            async move {
                store.seed(|snapshot| {
                    snapshot.identity.accounts.get_mut(&id).unwrap().state = state;
                });
            }
        },
    )
    .await;
}

#[tokio::test]
async fn otp_repository_contract_on_fake() {
    let store = FakeStore::new();
    otp_repository_contract(
        &FakeUnitOfWork::new(store.clone()),
        &FakeUnitOfWork::new(FakeStore::new()),
        &FakeOtpRepository::new(store.clone()),
        &FakeAccountRepository::new(store),
    )
    .await;
}

#[tokio::test]
async fn identity_session_repository_contract_on_fake() {
    let store = FakeStore::new();
    identity_session_repository_contract(
        &FakeUnitOfWork::new(store.clone()),
        &FakeUnitOfWork::new(FakeStore::new()),
        &FakeSessionRepository::new(store.clone()),
        &FakeAccountRepository::new(store),
    )
    .await;
}
