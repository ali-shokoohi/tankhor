//! T418: complete real-SQL audit action inventory and scheduled attribution.
use admin::{
    domain::{
        admin_state::{AdminState, Eligibility, SecurityEpoch},
        audit::{Actor, AuditAction, Executor, ReasonCode},
    },
    ports::{
        admin_repository::{AdminRepository, IdentityDigest},
        audit_repository::{AuditFilter, AuditQuery, AuditRepository},
    },
};
use infra_postgres::{
    admin_repository::PostgresAdminRepository, audit_repository::PostgresAuditRepository,
    unit_of_work::PostgresUnitOfWork,
};
use kernel::ports::unit_of_work::{TransactionMode, UnitOfWork};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::{contracts::audit_repository::action_inventory, fixtures::database::FixtureDatabase};

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn foundation_actions_have_complete_attributed_audit(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .expect("connect migrated fixture database");
    database
        .verify_migrated_and_role_separation()
        .await
        .expect("restricted runtime role and migrations must be ready");
    // Worker attribution is absent until a scheduled request actually executes.
    let uow = PostgresUnitOfWork::new(database.connect_runtime_pool(4).await.unwrap());
    let admins = PostgresAdminRepository::new(uow.clone());
    let audits = PostgresAuditRepository::new(uow.clone());
    let mut tx = uow.begin(TransactionMode::ReadWrite).await.unwrap();
    for suffix in 1..=4_u8 {
        let id = format!("019a53a0-0000-7000-8000-{suffix:012x}")
            .parse()
            .unwrap();
        admins
            .invite(
                &mut tx,
                AdminState::new(id, Eligibility::Active, SecurityEpoch::new(0)),
                IdentityDigest::new([suffix; 32]),
            )
            .await
            .unwrap();
    }
    let inventory = action_inventory();
    for entry in &inventory {
        audits
            .append(&mut tx, entry.clone())
            .await
            .unwrap_or_else(|error| panic!("append {:?}: {error:?}", entry.action()));
        // Exact retry identity is idempotent, never a second action.
        audits
            .append(&mut tx, entry.clone())
            .await
            .unwrap_or_else(|error| panic!("retry {:?}: {error:?}", entry.action()));
    }
    uow.commit(tx).await.unwrap();

    let mut tx = uow.begin(TransactionMode::ReadOnly).await.unwrap();
    let page = audits
        .search(
            &mut tx,
            AuditQuery::new(
                AuditFilter::new(None, None, None, None, None).unwrap(),
                None,
                100,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    uow.commit(tx).await.unwrap();
    assert_eq!(page.entries, inventory);
    assert_eq!(page.entries.len(), 17);
    assert!(page.next.is_none());
    for entry in &page.entries {
        assert_ne!(entry.id(), entry.event_key());
        let safe = format!("{entry:?}");
        for canary in [
            "09120000001",
            "+989120000001",
            "123456",
            "987001",
            "session-key",
            "totp-secret",
            "otpauth://",
            "photo-canary",
            "payment-canary",
            "provider-key",
        ] {
            assert!(!safe.contains(canary));
        }
    }
    let cancellation = page
        .entries
        .iter()
        .find(|entry| entry.action() == AuditAction::ScheduledCancelled)
        .unwrap();
    assert_eq!(
        cancellation.actor(),
        Actor::Admin("019a53a0-0000-7000-8000-000000000001".parse().unwrap())
    );
    assert_eq!(cancellation.reason(), ReasonCode::AdminRevoked);
    assert_eq!(
        cancellation.metadata().executor(),
        Some(Executor::SystemWorker)
    );
    assert!(cancellation.metadata().approver().is_some());

    check_maintenance_sql_constraint(uow.pool()).await;

    database.close().await;
}

async fn check_maintenance_sql_constraint(pool: &sqlx::PgPool) {
    for (actor, reason, factor, after) in [
        ("admin", "authentication", Some("totp"), None),
        ("recovery_coordinator", "admin_recovery", Some("totp"), None),
        ("admin", "admin_recovery", None, None),
        ("admin", "admin_recovery", Some("totp"), Some("active")),
    ] {
        let err = sqlx::query("INSERT INTO audit_log(id,event_key,actor_id,subject_id,actor_type,subject_type,action,occurred_at,reason_code,factor,after_eligibility)
            SELECT gen_random_uuid(),gen_random_uuid(),actor_id,subject_id,$1,'admin','maintenance_enrollment_completed',occurred_at,$2,$3,$4 FROM audit_log WHERE action='maintenance_enrollment_completed'")
            .bind(actor).bind(reason).bind(factor).bind(after).execute(pool).await.unwrap_err();
        assert_eq!(
            err.as_database_error().unwrap().constraint(),
            Some("audit_log_actor_action_check")
        );
    }
}
