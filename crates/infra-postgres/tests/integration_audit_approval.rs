//! T428: real exact-version approval and safe audit commit atomically.
#[path = "support/settings.rs"]
mod settings;

use admin::{
    application::{
        approve::{Approve, ApproveInput},
        preview::{Preview, PreviewEvidence, PreviewInput},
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
async fn audit_approval_matches_committed_action(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    let fixture = RealSettingsFixture::connect(database).await;
    fixture.seed_authenticated_admins().await;
    fixture.seed_foundation(100).await.unwrap();
    let draft = fixture
        .save_draft(creator_session(), None, None, ChangeValue::Number(20))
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
        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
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
    let service = Approve {
        uow: &fixture.services.uow,
        sessions: &fixture.services.sessions,
        admins: &fixture.services.admins,
        settings: &fixture.services.settings,
        flags: &fixture.services.flags,
        changes: &fixture.services.changes,
        audit: &fixture.services.audit,
        clock: &fixture.services.clock,
        ids: &fixture.services.ids,
        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
    };
    let input = ApproveInput {
        actor: creator_session(),
        change: draft.id().to_string(),
        preview: report.id().to_string(),
    };
    fixture.install_audit_rejection().await;
    assert!(service.execute(input.clone()).await.is_err());
    let approvals: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM change_approvals")
        .fetch_one(fixture.services.uow.pool())
        .await
        .unwrap();
    assert_eq!(approvals, 0);
    assert!(
        fixture
            .audit_entries(AuditAction::Approved)
            .await
            .is_empty()
    );

    fixture.remove_audit_rejection().await;
    let approval = service.execute(input).await.unwrap();
    let entries = fixture.audit_entries(AuditAction::Approved).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.actor(), Actor::Admin(creator_admin()));
    assert_eq!(entry.subject(), Subject::Change(draft.id()));
    assert_eq!(entry.occurred_at(), now());
    assert_eq!(entry.reason(), ReasonCode::ChangeApproval);
    let AuditMetadata::Approval(metadata) = entry.metadata() else {
        panic!("wrong audit metadata")
    };
    assert_eq!(metadata.revision_id(), draft.head().unwrap());
    assert_eq!(metadata.baseline_version(), draft.baseline_version());
    assert_eq!(metadata.preview_id(), report.id());
    assert_eq!(approval.approved_report().id(), report.id());
    let approvals: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM change_approvals")
        .fetch_one(fixture.services.uow.pool())
        .await
        .unwrap();
    assert_eq!(approvals, 1);
    let safe = format!("{entry:?}");
    for canary in ["evidence", "payload", "session", "secret", "assertion"] {
        assert!(!safe.contains(canary));
    }
    fixture.close().await;
}
