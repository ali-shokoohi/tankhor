//! T474: absence of operator evidence must be rejected before database access.
use admin::application::restore_authorize_enrollment::RestoreAuthorizeEnrollment;
use admin::ports::{admin_repository::MockAdminRepository, audit_repository::MockAuditRepository};
use kernel::ports::unit_of_work::MockUnitOfWork;

#[tokio::test]
async fn missing_restore_approval_never_opens_an_authorization_transaction() {
    let mut uow = MockUnitOfWork::new();
    uow.expect_begin().never();
    let admins = MockAdminRepository::new();
    let audit = MockAuditRepository::new();
    let service = RestoreAuthorizeEnrollment::new(&uow, &admins, &audit);
    let target = "019a53a0-0000-7000-8000-000000000002".parse().unwrap();
    assert!(service.execute(target, None).await.is_err());
}
