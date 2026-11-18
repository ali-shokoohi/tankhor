//! T464: real flag workflow keeps flags OFF with intact history when readiness blocks.
#[path = "support/flags.rs"]
mod flags;
#[path = "support/settings.rs"]
mod settings;

use admin::domain::{
    audit::AuditAction,
    flag::{FlagKey, launch_flags},
    flag_readiness::{CapabilityEvidence, ReadinessStatus},
    publication::PublicationState,
};
use flags::RealFlagFixture;
use kernel::error::ErrorCode;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::fixtures::database::FixtureDatabase;

async fn prepared(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) -> RealFlagFixture {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    RealFlagFixture::prepare(database).await
}

async fn prepared_controlled(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) -> RealFlagFixture {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    RealFlagFixture::prepare_controlled(database).await
}

const PASS: CapabilityEvidence = CapabilityEvidence::new(true, Some(true));
const KEY: FlagKey = FlagKey::PartnerWidgetApi;

async fn approved(
    fixture: &RealFlagFixture,
) -> (
    admin::domain::change_revision::ChangeDraft,
    admin::domain::change_approval::Approval,
) {
    fixture.set_evidence(KEY, PASS);
    let draft = fixture.save_enable_draft(KEY).await.unwrap();
    let report = fixture.preview(&draft).await.unwrap();
    assert_eq!(report.readiness(), Some(ReadinessStatus::Ready));
    let approval = fixture.approve(&draft, &report).await.unwrap();
    (draft, approval)
}

async fn assert_blocked_and_preserved(fixture: &RealFlagFixture, key: FlagKey) {
    assert!(
        !fixture.live_value(key).await,
        "{} must stay OFF",
        key.as_str()
    );
    assert_eq!(fixture.history_len(key).await, 1);
    assert_eq!(fixture.publication_count().await, 0);
    assert!(
        fixture
            .base
            .audit_entries(AuditAction::Published)
            .await
            .is_empty()
    );
    assert_eq!(fixture.flag_count().await, 6);
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn real_flag_workflow_preserves_off_and_history_when_readiness_blocks(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let fixture = prepared(admin_pool_options, admin_options).await;
    for flag in launch_flags() {
        let key = flag.key();
        let draft = fixture.save_enable_draft(key).await.unwrap();
        let report = fixture.preview(&draft).await.unwrap();
        assert_eq!(report.readiness(), Some(ReadinessStatus::NotDelivered));
        let error = fixture.approve(&draft, &report).await.unwrap_err();
        assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable);
        // Fresh pool reads: nothing of the rejected approval survived the rollback.
        let approval_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM change_approvals")
            .fetch_one(fixture.base.services.uow.pool())
            .await
            .unwrap();
        assert_eq!(
            approval_count, 0,
            "fresh read must find no rejected approval"
        );
        assert!(!fixture.live_value(key).await, "{} OFF", key.as_str());
        assert_eq!(fixture.history_len(key).await, 1);
        assert!(
            fixture
                .base
                .audit_entries(AuditAction::Approved)
                .await
                .is_empty(),
            "no approval audit for a rejected approval"
        );
    }
    assert_eq!(fixture.publication_count().await, 0);
    assert!(
        fixture
            .base
            .audit_entries(AuditAction::Published)
            .await
            .is_empty()
    );
    assert_eq!(fixture.flag_count().await, 6);
    fixture.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn real_service_chain_enables_flag_with_trusted_delivered_pass_evidence(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let fixture = prepared_controlled(admin_pool_options, admin_options).await;
    let (draft, approval) = approved(&fixture).await;
    assert_eq!(
        fixture
            .base
            .audit_entries(AuditAction::Approved)
            .await
            .len(),
        1
    );
    assert!(!fixture.live_value(KEY).await);

    let state = fixture.publish(&draft, &approval).await.unwrap();
    assert_eq!(state, PublicationState::Completed);
    // Fresh reads after commit.
    assert!(fixture.live_value(KEY).await);
    assert_eq!(fixture.history_len(KEY).await, 2);
    assert_eq!(fixture.publication_count().await, 1);
    assert_eq!(
        fixture
            .base
            .audit_entries(AuditAction::Published)
            .await
            .len(),
        1
    );

    let retry = fixture.publish(&draft, &approval).await.unwrap();
    assert_eq!(retry, PublicationState::Completed);
    assert_eq!(fixture.history_len(KEY).await, 2);
    assert_eq!(fixture.publication_count().await, 1);
    assert_eq!(
        fixture
            .base
            .audit_entries(AuditAction::Published)
            .await
            .len(),
        1
    );
    fixture.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn real_flag_workflow_blocks_unknown_readiness_evidence(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let fixture = prepared_controlled(admin_pool_options, admin_options).await;
    let (draft, approval) = approved(&fixture).await;
    fixture.set_evidence(KEY, CapabilityEvidence::new(true, None));
    let error = fixture.publish(&draft, &approval).await.unwrap_err();
    assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable);
    assert_blocked_and_preserved(&fixture, KEY).await;
    fixture.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn real_flag_workflow_blocks_failed_readiness_evidence(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let fixture = prepared_controlled(admin_pool_options, admin_options).await;
    let (draft, approval) = approved(&fixture).await;
    fixture.set_evidence(KEY, CapabilityEvidence::new(true, Some(false)));
    let error = fixture.publish(&draft, &approval).await.unwrap_err();
    assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable);
    assert_blocked_and_preserved(&fixture, KEY).await;
    fixture.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn real_flag_workflow_blocks_evidence_reverting_to_not_delivered(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let fixture = prepared_controlled(admin_pool_options, admin_options).await;
    let (draft, approval) = approved(&fixture).await;
    fixture.set_evidence(KEY, CapabilityEvidence::new(false, None));
    let error = fixture.publish(&draft, &approval).await.unwrap_err();
    assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable);
    assert_blocked_and_preserved(&fixture, KEY).await;
    fixture.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn real_flag_workflow_rejects_changed_semantic_evidence_then_accepts_restored(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let fixture = prepared_controlled(admin_pool_options, admin_options).await;
    let (draft, approval) = approved(&fixture).await;
    fixture.set_evidence_with_source(KEY, PASS, "rotated-capability-evidence");
    let error = fixture.publish(&draft, &approval).await.unwrap_err();
    assert_eq!(error.code(), ErrorCode::StaleRevision);
    assert_blocked_and_preserved(&fixture, KEY).await;

    fixture.set_evidence(KEY, PASS);
    let state = fixture.publish(&draft, &approval).await.unwrap();
    assert_eq!(state, PublicationState::Completed);
    assert!(fixture.live_value(KEY).await);
    assert_eq!(fixture.history_len(KEY).await, 2);
    fixture.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn real_flag_workflow_rejects_approval_when_evidence_degrades_before_approve(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let fixture = prepared_controlled(admin_pool_options, admin_options).await;
    fixture.set_evidence(KEY, PASS);
    let draft = fixture.save_enable_draft(KEY).await.unwrap();
    let report = fixture.preview(&draft).await.unwrap();
    fixture.set_evidence(KEY, CapabilityEvidence::new(true, Some(false)));
    let error = fixture.approve(&draft, &report).await.unwrap_err();
    assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable);
    let approvals: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM change_approvals")
        .fetch_one(fixture.base.services.uow.pool())
        .await
        .unwrap();
    assert_eq!(approvals, 0);
    assert_blocked_and_preserved(&fixture, KEY).await;
    fixture.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn real_scheduled_flag_block_is_durable_and_retries_after_evidence_recovers(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let fixture = prepared_controlled(admin_pool_options, admin_options).await;
    fixture.set_evidence(KEY, PASS);
    let draft = fixture.save_scheduled_draft(KEY).await.unwrap();
    let report = fixture.preview(&draft).await.unwrap();
    let approval = fixture.approve(&draft, &report).await.unwrap();
    let request = fixture.schedule(&draft, &approval).await.unwrap();
    fixture
        .base
        .services
        .clock
        .set(settings::now() + time::Duration::days(200));

    fixture.set_evidence(KEY, CapabilityEvidence::new(true, Some(false)));
    let error = fixture.run_scheduled(&request).await.unwrap_err();
    assert_eq!(error.code(), ErrorCode::PrerequisiteUnavailable);
    assert_eq!(fixture.publication_states().await, ["blocked"]);
    let actor = fixture
        .base
        .fresh_creator_session(settings::now() + time::Duration::days(200))
        .await;
    let persisted = fixture.change_publications(&draft, actor).await.unwrap();
    assert_eq!(persisted.len(), 1);
    assert_eq!(persisted[0].id(), request.id());
    assert_eq!(persisted[0].state(), PublicationState::Blocked);
    assert_eq!(
        persisted[0].blocked_reason(),
        Some(admin::domain::publication::PublicationBlockedReason::CapabilityNotDelivered)
    );
    assert!(!fixture.live_value(KEY).await);
    assert_eq!(fixture.history_len(KEY).await, 1);
    assert!(
        fixture
            .base
            .audit_entries(AuditAction::Published)
            .await
            .is_empty()
    );

    fixture.set_evidence(KEY, PASS);
    assert_eq!(
        fixture.run_scheduled(&request).await.unwrap(),
        PublicationState::Completed
    );
    assert_eq!(fixture.publication_states().await, ["completed"]);
    assert!(fixture.live_value(KEY).await);
    assert_eq!(fixture.history_len(KEY).await, 2);
    assert_eq!(
        fixture
            .base
            .audit_entries(AuditAction::Published)
            .await
            .len(),
        1
    );
    fixture.close().await;
}
