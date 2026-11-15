//! T429: real scheduled-request and safe audit commit atomically.
#[path = "support/settings.rs"]
mod settings;

use admin::{
    application::{
        approve::{Approve, ApproveInput},
        preview::{Preview, PreviewEvidence, PreviewInput},
        save_draft::ScheduleInput,
        schedule_publish::{SchedulePublish, SchedulePublishInput},
    },
    domain::{
        audit::{Actor, AuditAction, AuditMetadata, ReasonCode, Subject},
        change_revision::ChangeValue,
        formats::FormatSet,
        impact_uploads::UploadPolicySnapshot,
    },
};
use settings::{RealSettingsFixture, creator_admin, creator_session, now};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::fixtures::database::FixtureDatabase;

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn audit_schedule_matches_committed_action(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    let fixture = RealSettingsFixture::connect(database).await;
    fixture.seed_authenticated_admins().await;
    fixture.seed_foundation(100).await.unwrap();
    let schedule = ScheduleInput {
        local: "2026-01-01T00:30".into(),
        zone: Some("UTC".into()),
    };
    let draft = fixture
        .save_draft_with_schedule(
            creator_session(),
            None,
            None,
            ChangeValue::Number(20),
            Some(schedule),
        )
        .await
        .unwrap();
    let report = Preview {
        uow: &fixture.services.uow,
        sessions: &fixture.services.sessions,
        admins: &fixture.services.admins,
        settings: &fixture.services.settings,
        flags: &fixture.services.flags,
        changes: &fixture.services.changes,
        audit: &fixture.services.audit,
        clock: &fixture.services.clock,
        ids: &fixture.services.ids,
    }
    .execute(PreviewInput {
        actor: creator_session(),
        change: draft.id().to_string(),
        revision: draft.head().unwrap().to_string(),
        evidence: PreviewEvidence::Upload(UploadPolicySnapshot::new(20, 512, FormatSet::all())),
    })
    .await
    .unwrap()
    .report;
    let approval = Approve {
        uow: &fixture.services.uow,
        sessions: &fixture.services.sessions,
        admins: &fixture.services.admins,
        settings: &fixture.services.settings,
        flags: &fixture.services.flags,
        changes: &fixture.services.changes,
        audit: &fixture.services.audit,
        clock: &fixture.services.clock,
        ids: &fixture.services.ids,
    }
    .execute(ApproveInput {
        actor: creator_session(),
        change: draft.id().to_string(),
        preview: report.id().to_string(),
    })
    .await
    .unwrap();
    let service = SchedulePublish {
        uow: &fixture.services.uow,
        sessions: &fixture.services.sessions,
        admins: &fixture.services.admins,
        settings: &fixture.services.settings,
        flags: &fixture.services.flags,
        changes: &fixture.services.changes,
        publications: &fixture.services.publications,
        audit: &fixture.services.audit,
        clock: &fixture.services.clock,
        ids: &fixture.services.ids,
    };
    let input = SchedulePublishInput {
        actor: creator_session(),
        change: draft.id().to_string(),
        approval: approval.id().to_string(),
        local_time: "2026-01-01T00:30".into(),
        zone: Some("UTC".into()),
        reschedules: None,
    };
    fixture.install_audit_rejection().await;
    assert!(service.execute(input.clone()).await.is_err());
    let requests: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM publication_requests")
        .fetch_one(fixture.services.uow.pool())
        .await
        .unwrap();
    assert_eq!(requests, 0);
    assert!(
        fixture
            .audit_entries(AuditAction::Scheduled)
            .await
            .is_empty()
    );

    fixture.remove_audit_rejection().await;
    let request = service.execute(input).await.unwrap();
    let entries = fixture.audit_entries(AuditAction::Scheduled).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.actor(), Actor::Admin(creator_admin()));
    assert_eq!(entry.subject(), Subject::Change(draft.id()));
    assert_eq!(entry.occurred_at(), now());
    assert_eq!(entry.reason(), ReasonCode::ChangeScheduled);
    let AuditMetadata::Schedule(metadata) = entry.metadata() else {
        panic!("wrong audit metadata")
    };
    assert_eq!(metadata.revision_id(), draft.head().unwrap());
    assert_eq!(metadata.approval_id(), approval.id());
    assert_eq!(metadata.scheduled_at().utc(), request.scheduled_at());
    let requests: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM publication_requests")
        .fetch_one(fixture.services.uow.pool())
        .await
        .unwrap();
    assert_eq!(requests, 1);
    let safe = format!("{entry:?}");
    for canary in ["evidence", "payload", "session", "secret", "assertion"] {
        assert!(!safe.contains(canary));
    }
    fixture.close().await;
}
