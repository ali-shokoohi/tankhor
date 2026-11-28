//! An independently approved grant must never be inferred from the restored roster.
#[path = "support/access.rs"]
mod access;

use access::{RealAccess, admin_id};
use admin::{
    application::restore_authorize_enrollment::RestoreAuthorizeEnrollment,
    domain::admin_state::{AdminState, Eligibility, SecurityEpoch},
    ports::admin_repository::AdminRepository,
};
use kernel::ports::unit_of_work::{TransactionMode, UnitOfWork};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::fixtures::database::FixtureDatabase;

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn restored_admin_without_approval_has_no_enrollment_grant(
    pool: PgPoolOptions,
    options: PgConnectOptions,
) {
    let db = FixtureDatabase::connect(pool, options).await.unwrap();
    let access = RealAccess::connect(db).await;
    let disabled = AdminState::new(admin_id(), Eligibility::Deactivated, SecurityEpoch::new(7));
    access.seed_admin(&disabled).await;
    let before = access.audit_count().await;
    let service = RestoreAuthorizeEnrollment::new(&access.uow, &access.admins, &access.audit);
    assert!(service.execute(admin_id(), None).await.is_err());
    let mut tx = access.uow.begin(TransactionMode::ReadOnly).await.unwrap();
    assert_eq!(
        access.admins.get(&mut tx, admin_id()).await.unwrap(),
        Some(disabled)
    );
    access.uow.commit(tx).await.unwrap();
    assert_eq!(access.audit_count().await, before);
}
