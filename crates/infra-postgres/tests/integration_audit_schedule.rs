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
async fn historical_zone_recovers_only_exact_approved_revision(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    use admin::domain::{
        audit::{AuditEntry, AuditInput, ScheduleMetadata, ZoneEvidence},
        change_approval::Approval,
        change_preview::{EffectRule, ImpactProvenance, PreviewReport},
    };
    use admin::ports::{audit_repository::AuditRepository, change_repository::ChangeRepository};
    use kernel::ports::unit_of_work::{TransactionMode, UnitOfWork};
    let fixture =
        RealSettingsFixture::connect(FixtureDatabase::connect(options, connect).await.unwrap())
            .await;
    fixture.seed_authenticated_admins().await;
    fixture.seed_foundation(100).await.unwrap();
    let draft = fixture
        .save_draft_with_schedule(
            creator_session(),
            None,
            None,
            ChangeValue::Number(20),
            Some(ScheduleInput {
                local: "2026-01-01T02:00".into(),
                zone: Some("Europe/Berlin".into()),
            }),
        )
        .await
        .unwrap();
    let report = PreviewReport::new(
        settings::id(600),
        &draft,
        settings::first_editor_admin(),
        ImpactProvenance::new("policy", "source", now()).unwrap(),
        EffectRule::new("unchanged").unwrap(),
        vec![],
    )
    .unwrap();
    let approval = Approval::new(
        settings::id(601),
        settings::first_editor_admin(),
        &report,
        now(),
    )
    .unwrap();
    let mut tx = fixture
        .services
        .uow
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    fixture
        .services
        .changes
        .save_preview(&mut tx, report)
        .await
        .unwrap();
    fixture
        .services
        .changes
        .save_approval(&mut tx, approval.clone())
        .await
        .unwrap();
    fixture.services.uow.commit(tx).await.unwrap();
    let next = fixture
        .save_draft_with_schedule(
            creator_session(),
            Some(draft.id()),
            draft.head(),
            ChangeValue::Number(21),
            Some(ScheduleInput {
                local: "2026-01-01T04:30".into(),
                zone: Some("Asia/Tehran".into()),
            }),
        )
        .await
        .unwrap();
    sqlx::query("INSERT INTO change_approvals (id,preview_id,change_id,revision_id,setting_key,flag_key,baseline_setting_version,baseline_flag_version,approver_id,approved_at) SELECT $1,preview_id,change_id,$2,setting_key,flag_key,baseline_setting_version,baseline_flag_version,approver_id,approved_at FROM change_approvals WHERE id=$3")
        .bind(settings::id::<kernel::ids::ApprovalId>(602).as_uuid()).bind(next.head().unwrap().as_uuid()).bind(approval.id().as_uuid()).execute(fixture.database.admin_pool()).await.unwrap();
    for case in 0..7_u16 {
        let revision = if case == 2 {
            next.head().unwrap()
        } else {
            draft.head().unwrap()
        };
        let change = if case == 1 {
            settings::id(699)
        } else {
            draft.id()
        };
        let approval_id = if case == 3 {
            settings::id(699)
        } else if case == 6 {
            settings::id(602)
        } else {
            approval.id()
        };
        let occurred_at = now()
            - if case == 5 {
                time::Duration::SECOND
            } else {
                time::Duration::ZERO
            };
        let scheduled_at = draft.current().unwrap().scheduled_at().unwrap().utc()
            + if case == 4 {
                time::Duration::SECOND
            } else {
                time::Duration::ZERO
            };
        sqlx::query("INSERT INTO audit_log (id,event_key,actor_type,actor_id,action,subject_type,subject_id,occurred_at,reason_code,revision_id,approval_id,scheduled_at) VALUES ($1,$2,'admin',$3,'scheduled','change',$4,$5,'change_scheduled',$6,$7,$8)")
            .bind(settings::id::<kernel::ids::AuditId>(700 + case).as_uuid()).bind(settings::id::<kernel::ids::AuditId>(800 + case).as_uuid()).bind(settings::second_editor_admin().as_uuid()).bind(change.as_uuid()).bind(occurred_at).bind(revision.as_uuid()).bind(approval_id.as_uuid()).bind(scheduled_at)
            .execute(fixture.database.admin_pool()).await.unwrap();
    }
    let entries = fixture.audit_entries(AuditAction::Scheduled).await;
    assert_eq!(entries.len(), 7);
    for entry in entries {
        assert_eq!(entry.actor(), Actor::Admin(settings::second_editor_admin()));
        let AuditMetadata::Schedule(metadata) = entry.metadata() else {
            panic!("missing schedule")
        };
        if entry.id() == settings::id(700) {
            assert_eq!(
                metadata.zone,
                ZoneEvidence::Known(
                    admin::domain::audit::AuditZone::parse("Europe/Berlin".into()).unwrap()
                ),
                "recover original immutable revision, never current head"
            );
        } else {
            assert_eq!(metadata.zone, ZoneEvidence::Unavailable);
        }
    }
    // Equality on a recovered row must be proved without rewriting that row.
    for (zone, identical) in [("Europe/Berlin", true), ("Asia/Tehran", false)] {
        let event = AuditEntry::try_from(AuditInput {
            id: settings::id(700),
            event_key: settings::id(800),
            actor: Some(Actor::Admin(settings::second_editor_admin())),
            action: Some(AuditAction::Scheduled),
            subject: Some(Subject::Change(draft.id())),
            occurred_at: Some(now()),
            reason: Some(ReasonCode::ChangeScheduled),
            metadata: AuditMetadata::Schedule(ScheduleMetadata::new(
                draft.head().unwrap(),
                approval.id(),
                admin::domain::scheduled_time::ScheduledTime::authorized_execution(
                    draft.current().unwrap().scheduled_at().unwrap().utc(),
                    zone.into(),
                ),
            )),
        })
        .unwrap();
        let mut tx = fixture
            .services
            .uow
            .begin(TransactionMode::ReadWrite)
            .await
            .unwrap();
        let result = fixture.services.audit.append(&mut tx, event).await;
        if identical {
            result.unwrap();
            fixture.services.uow.commit(tx).await.unwrap();
        } else {
            assert_eq!(
                result.unwrap_err().code(),
                kernel::error::ErrorCode::IdempotencyConflict
            );
            fixture.services.uow.rollback(tx).await.unwrap();
        }
    }
    let missing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_log WHERE action = 'scheduled' AND draft_scheduled_zone IS NULL").fetch_one(fixture.database.admin_pool()).await.unwrap();
    assert_eq!(missing, 7, "reads must not backfill immutable history");
    fixture.close().await;
}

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
        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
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

        capabilities: admin::domain::flag_readiness::CapabilityEvidenceSource::registered(),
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
    assert_eq!(metadata.revision_id, draft.head().unwrap());
    assert_eq!(metadata.approval_id, approval.id());
    assert_eq!(metadata.scheduled_at, request.scheduled_at());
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
