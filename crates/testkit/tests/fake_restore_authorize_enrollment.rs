//! T474: a restored identity is never evidence of independent approval.
use admin::{
    application::restore_authorize_enrollment::RestoreAuthorizeEnrollment,
    domain::admin_state::{AdminState, Eligibility, SecurityEpoch},
};
use testkit::fakes::{
    admin_repository::FakeAdminRepository, audit_repository::FakeAuditRepository, store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};

#[tokio::test]
async fn restored_roster_without_independent_approval_stays_disabled() {
    let store = FakeStore::new();
    let target = "019a53a0-0000-7000-8000-000000000002".parse().unwrap();
    store.seed(|s| {
        s.admins.insert(
            target,
            AdminState::new(target, Eligibility::Deactivated, SecurityEpoch::new(7)),
        );
    });
    let before = store.try_read_committed().unwrap();
    let uow = FakeUnitOfWork::new(store.clone());
    let admins = FakeAdminRepository::new(store.clone());
    let audit = FakeAuditRepository::new(store.clone());
    let service = RestoreAuthorizeEnrollment::new(&uow, &admins, &audit);
    assert!(service.execute(target, None).await.is_err());
    let after = store.try_read_committed().unwrap();
    assert_eq!(after.admins, before.admins);
    assert_eq!(after.audit_entries, before.audit_entries);
    assert!(after.admin_sessions.is_empty());
    assert!(after.admin_pending.is_empty());
    assert!(after.admin_credentials.is_empty());
}
