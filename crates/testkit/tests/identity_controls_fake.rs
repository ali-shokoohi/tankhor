use testkit::{
    contracts::identity_controls::{
        analytics_repository_contract, identity_audit_repository_contract,
        identity_rate_limiter_contract, origin_repository_contract,
    },
    fakes::{
        identity::{
            FakeAnalyticsRepository, FakeIdentityAuditRepository, FakeOriginRepository,
            FakeRateLimiter,
        },
        store::FakeStore,
        unit_of_work::FakeUnitOfWork,
    },
};

#[tokio::test]
async fn origin_repository_contract_on_fake() {
    let store = FakeStore::new();
    origin_repository_contract(
        &FakeUnitOfWork::new(store.clone()),
        &FakeUnitOfWork::new(FakeStore::new()),
        &FakeOriginRepository::new(store),
    )
    .await;
}

#[tokio::test]
async fn identity_rate_limiter_contract_on_fake() {
    let store = FakeStore::new();
    identity_rate_limiter_contract(
        &FakeUnitOfWork::new(store.clone()),
        &FakeUnitOfWork::new(FakeStore::new()),
        &FakeRateLimiter::new(store),
    )
    .await;
}

#[tokio::test]
async fn identity_audit_repository_contract_on_fake() {
    let store = FakeStore::new();
    identity_audit_repository_contract(
        &FakeUnitOfWork::new(store.clone()),
        &FakeUnitOfWork::new(FakeStore::new()),
        &FakeIdentityAuditRepository::new(store.clone()),
        |key| {
            let store = &store;
            async move {
                store
                    .try_read_committed()
                    .unwrap()
                    .identity
                    .audit
                    .get(&key)
                    .cloned()
            }
        },
    )
    .await;
}

#[tokio::test]
async fn analytics_repository_contract_on_fake() {
    let store = FakeStore::new();
    analytics_repository_contract(
        &FakeUnitOfWork::new(store.clone()),
        &FakeUnitOfWork::new(FakeStore::new()),
        &FakeAnalyticsRepository::new(store.clone()),
        |key| {
            let store = &store;
            async move {
                store
                    .try_read_committed()
                    .unwrap()
                    .identity
                    .analytics
                    .get(&key)
                    .cloned()
            }
        },
    )
    .await;
}
