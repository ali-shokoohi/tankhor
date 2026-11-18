//! T430: real publication and scheduled-cancellation audit acceptance.
#[path = "support/publication.rs"]
mod publication;

use admin::{
    application::scheduled_publish::ScheduledPublish,
    domain::{
        audit::{Actor, AuditAction, Executor, ReasonCode, Subject},
        publication::{PublicationCancellationReason, PublicationState},
        settings::SettingKey,
    },
    ports::{
        audit_repository::{AuditFilter, AuditQuery, AuditRepository as _},
        publication_repository::PublicationRepository as _,
    },
};
use infra_postgres::publication_repository::PostgresPublicationRepository;
use kernel::{
    ids::VersionId,
    ports::unit_of_work::{TransactionMode, UnitOfWork as _},
};
use publication::*;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::{
    fakes::{clock::FixedClock, id_generator::SequenceIdGenerator},
    fixtures::database::FixtureDatabase,
};

async fn entries(
    fixture: &RealPublicationFixture,
    action: AuditAction,
) -> Vec<admin::domain::audit::AuditReadEntry> {
    let mut tx = fixture.uow.begin(TransactionMode::ReadOnly).await.unwrap();
    let page = fixture
        .audits
        .search(
            &mut tx,
            AuditQuery::new(
                AuditFilter::new(None, Some(action), None, None, None).unwrap(),
                None,
                100,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    fixture.uow.commit(tx).await.unwrap();
    assert!(page.next.is_none());
    page.entries
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn audit_publication_matches_committed_action(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    let fixture = RealPublicationFixture::connect(database).await;
    fixture.seed_admins().await;
    let publications = PostgresPublicationRepository::new(fixture.uow.clone());
    let clock = FixedClock::new(now());
    let ids = SequenceIdGenerator::new(50_000);
    let service = ScheduledPublish {
        uow: &fixture.uow,
        admins: &fixture.admins,
        settings: &fixture.settings,
        flags: &fixture.flags,
        changes: &fixture.changes,
        publications: &publications,
        audit: &fixture.audits,
        clock: &clock,
        ids: &ids,

        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    };
    let request = fixture
        .seed_scheduled_publication(600, SettingKey::StudioTempUploadDays)
        .await;

    fixture.install_audit_rejection().await;
    assert!(service.execute(request.id()).await.is_err());
    let mut tx = fixture.uow.begin(TransactionMode::ReadOnly).await.unwrap();
    let pending = publications
        .get(&mut tx, request.id())
        .await
        .unwrap()
        .unwrap();
    fixture.uow.commit(tx).await.unwrap();
    assert_eq!(pending.state(), PublicationState::Pending);
    assert!(entries(&fixture, AuditAction::Published).await.is_empty());
    let live: uuid::Uuid =
        sqlx::query_scalar("SELECT current_version_id FROM settings WHERE key = $1")
            .bind(SettingKey::StudioTempUploadDays.as_str())
            .fetch_one(fixture.uow.pool())
            .await
            .unwrap();
    assert_eq!(live, id::<VersionId>(610).as_uuid());

    fixture.remove_audit_rejection().await;
    let completed = service.execute(request.id()).await.unwrap();
    assert_eq!(completed.state(), PublicationState::Completed);
    assert_eq!(completed.completed_at(), Some(now()));
    let published = entries(&fixture, AuditAction::Published).await;
    assert_eq!(published.len(), 1);
    let entry = &published[0];
    assert_eq!(entry.actor(), Actor::Admin(scheduler_admin()));
    assert_eq!(entry.subject(), Subject::Publication(request.id()));
    assert_eq!(entry.occurred_at(), now());
    assert_eq!(entry.reason(), ReasonCode::ScheduledPublication);
    let admin::domain::audit::AuditMetadata::Scheduled(metadata) = entry.metadata() else {
        panic!("wrong publication audit metadata")
    };
    assert_eq!(metadata.scheduled_at(), request.scheduled_at());
    assert_eq!(metadata.executed_at(), now());
    assert_eq!(entry.metadata().approver(), Some(approver_admin()));
    assert_eq!(entry.metadata().executor(), Some(Executor::SystemWorker));
    let live: uuid::Uuid =
        sqlx::query_scalar("SELECT current_version_id FROM settings WHERE key = $1")
            .bind(SettingKey::StudioTempUploadDays.as_str())
            .fetch_one(fixture.uow.pool())
            .await
            .unwrap();
    assert_eq!(
        Some(live),
        completed
            .completed_version_id()
            .map(kernel::ids::VersionId::as_uuid)
    );
    let repeated = service.execute(request.id()).await.unwrap();
    assert_eq!(repeated, completed);
    assert_eq!(entries(&fixture, AuditAction::Published).await.len(), 1);
    let safe = format!("{entry:?}");
    for canary in ["evidence", "payload", "session", "secret", "assertion"] {
        assert!(!safe.contains(canary));
    }

    let cancellation = fixture
        .seed_scheduled_publication(700, SettingKey::BuyerMaxPermanentPhotos)
        .await;
    fixture.revoke_admin(scheduler_admin()).await;
    fixture.install_audit_rejection().await;
    assert!(service.execute(cancellation.id()).await.is_err());
    let mut tx = fixture.uow.begin(TransactionMode::ReadOnly).await.unwrap();
    let pending = publications
        .get(&mut tx, cancellation.id())
        .await
        .unwrap()
        .unwrap();
    fixture.uow.commit(tx).await.unwrap();
    assert_eq!(pending.state(), PublicationState::Pending);
    assert!(
        entries(&fixture, AuditAction::ScheduledCancelled)
            .await
            .is_empty()
    );

    fixture.remove_audit_rejection().await;
    let cancelled = service.execute(cancellation.id()).await.unwrap();
    assert_eq!(cancelled.state(), PublicationState::Cancelled);
    assert_eq!(
        cancelled.cancellation_reason(),
        Some(PublicationCancellationReason::SchedulingAdminRevoked)
    );
    let cancellations = entries(&fixture, AuditAction::ScheduledCancelled).await;
    assert_eq!(cancellations.len(), 1);
    let entry = &cancellations[0];
    assert_eq!(entry.actor(), Actor::Admin(scheduler_admin()));
    assert_eq!(entry.subject(), Subject::Publication(cancellation.id()));
    assert_eq!(entry.reason(), ReasonCode::AdminRevoked);
    let admin::domain::audit::AuditMetadata::Scheduled(metadata) = entry.metadata() else {
        panic!("wrong cancellation audit metadata")
    };
    assert_eq!(metadata.scheduled_at(), cancellation.scheduled_at());
    assert_eq!(metadata.executed_at(), now());
    assert_eq!(entry.metadata().approver(), Some(approver_admin()));
    assert_eq!(entry.metadata().executor(), Some(Executor::SystemWorker));
    assert!(service.execute(cancellation.id()).await.is_err());
    assert_eq!(
        entries(&fixture, AuditAction::ScheduledCancelled)
            .await
            .len(),
        1
    );
    assert!(
        entries(&fixture, AuditAction::Published)
            .await
            .iter()
            .all(|entry| entry.subject() != Subject::Publication(cancellation.id()))
    );
    let live: uuid::Uuid =
        sqlx::query_scalar("SELECT current_version_id FROM settings WHERE key = $1")
            .bind(SettingKey::BuyerMaxPermanentPhotos.as_str())
            .fetch_one(fixture.uow.pool())
            .await
            .unwrap();
    assert_eq!(live, id::<VersionId>(710).as_uuid());
    fixture.close().await;
}
