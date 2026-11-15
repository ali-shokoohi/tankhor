//! T393: Publication schema constraints — unique approval, conditional state,
//! scheduling authority, reschedule linkage, due indexes.

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::fixtures::database::FixtureDatabase;

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn publication_schema_enforces_unique_approval_and_conditional_state(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let db = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    db.verify_migrated_and_role_separation().await.unwrap();
    let pool = db.connect_runtime_pool(4).await.unwrap();

    // 1. publication_requests table exists with required columns.
    let cols: Vec<String> = sqlx::query_scalar(
        "SELECT column_name FROM information_schema.columns WHERE table_name = 'publication_requests' ORDER BY ordinal_position",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    for required in [
        "id",
        "change_id",
        "revision_id",
        "preview_id",
        "approval_id",
        "approver_id",
        "setting_key",
        "flag_key",
        "baseline_setting_version",
        "baseline_flag_version",
        "scheduled_at",
        "zone",
        "state",
        "scheduling_admin_id",
        "scheduling_security_epoch",
        "urgent",
        "blocked_reason",
        "cancelled_reason",
        "cancelled_at",
        "completed_version_id",
        "completed_at",
        "reschedules_publication_id",
    ] {
        assert!(
            cols.iter().any(|c| c == required),
            "missing column: {required}"
        );
    }

    // 2. UNIQUE(approval_id) — one publication per approval.
    let has_unique_approval: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM pg_constraint
            WHERE conrelid = 'publication_requests'::regclass
              AND contype = 'u'
              AND conkey = (SELECT array_agg(attnum) FROM pg_attribute
                            WHERE attrelid = 'publication_requests'::regclass
                              AND attname = 'approval_id')
        )",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(has_unique_approval, "UNIQUE(approval_id) must exist");

    // 3. Composite FK (approval_id, approver_id) -> change_approvals(id, approver_id).
    let has_approval_fk: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM pg_constraint
            WHERE conrelid = 'publication_requests'::regclass
              AND contype = 'f'
              AND confrelid = 'change_approvals'::regclass
        )",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(has_approval_fk, "FK to change_approvals must exist");

    // 4. FK scheduling_admin_id -> admins(id).
    let has_scheduler_fk: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM pg_constraint
            WHERE conrelid = 'publication_requests'::regclass
              AND contype = 'f'
              AND confrelid = 'admins'::regclass
        )",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        has_scheduler_fk,
        "FK scheduling_admin_id -> admins must exist"
    );

    // 5. FK reschedules_publication_id -> publication_requests(id).
    let has_reschedule_fk: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM pg_constraint
            WHERE conrelid = 'publication_requests'::regclass
              AND contype = 'f'
              AND confrelid = 'publication_requests'::regclass
        )",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        has_reschedule_fk,
        "self-FK reschedules_publication_id must exist"
    );

    // 6. State CHECK constraint — pending/blocked/cancelled/completed.
    let has_state_check: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM pg_constraint
            WHERE conrelid = 'publication_requests'::regclass
              AND contype = 'c'
              AND pg_get_constraintdef(oid) LIKE '%pending%'
              AND pg_get_constraintdef(oid) LIKE '%blocked%'
              AND pg_get_constraintdef(oid) LIKE '%cancelled%'
              AND pg_get_constraintdef(oid) LIKE '%completed%'
        )",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(has_state_check, "state CHECK must include all four states");

    // 7. Conditional state integrity: cancelled has reason+time, no completed version.
    let has_cancel_check: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM pg_constraint
            WHERE conrelid = 'publication_requests'::regclass
              AND contype = 'c'
              AND pg_get_constraintdef(oid) LIKE '%cancelled_reason%'
              AND pg_get_constraintdef(oid) LIKE '%cancelled_at%'
        )",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        has_cancel_check,
        "cancelled state must require reason and time"
    );

    // 8. Due index excludes terminal states (partial index on scheduled_at).
    let due_indexes: Vec<String> = sqlx::query_scalar(
        "SELECT indexname FROM pg_indexes WHERE tablename = 'publication_requests'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let has_due_index = due_indexes.iter().any(|name| name.contains("due"));
    assert!(has_due_index, "due index on scheduled_at must exist");

    // Verify the due index is partial (excludes cancelled/completed).
    let due_index_def: Option<String> = sqlx::query_scalar(
        "SELECT indexdef FROM pg_indexes WHERE tablename = 'publication_requests' AND indexname LIKE '%due%'",
    )
    .fetch_optional(&pool)
    .await
    .unwrap();
    if let Some(def) = due_index_def {
        assert!(
            def.contains("pending") || def.contains("blocked"),
            "due index should be partial on pending/blocked: {def}"
        );
    }

    // 9. Immutable history: no UPDATE/DELETE on completed/cancelled rows.
    // Runtime role has UPDATE privilege for state transitions (pending->completed, etc.)
    // but immutability triggers reject UPDATE/DELETE on terminal rows.
    let has_immutability_guard: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM pg_trigger
            WHERE tgrelid = 'publication_requests'::regclass
              AND (tgname LIKE '%reject%' OR tgname LIKE '%immutable%')
        )",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        has_immutability_guard,
        "publication history must be immutable"
    );
}
