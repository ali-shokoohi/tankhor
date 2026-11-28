//! T406: the app-owned worker selects one coherent backend and resumes due work.

use admin::{
    domain::{
        admin_state::{AdminState, Eligibility, SecurityEpoch},
        audit::{Actor, AuditAction, Executor},
        change_approval::Approval,
        change_preview::{EffectRule, ImpactProvenance, PopulationEvidence, PreviewReport},
        change_revision::{ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue},
        publication::{PublicationRequest, PublicationState},
        scheduled_time::ScheduledTime,
        settings::{SettingKey, SettingValue},
    },
    ports::settings_repository::{SettingRecord, SettingVersion},
};
use app::{
    composition::BackendGroup,
    config::{AppConfig, ConfigError},
    worker::WorkerComposition,
};
use kernel::ids::{AdminId, ApprovalId, ChangeId, PreviewId, PublicationId, RevisionId, VersionId};
use time::OffsetDateTime;

fn id<T: std::str::FromStr>(n: u16) -> T {
    format!("019a53a0-9100-7000-8000-{n:012x}")
        .parse()
        .ok()
        .unwrap()
}

fn now() -> OffsetDateTime {
    time::macros::datetime!(2026-01-01 00:00 UTC)
}

#[tokio::test]
async fn real_worker_recovers_committed_otp_after_http_process_exit() {
    run_delivery_processes("receipt").await;
}

#[tokio::test]
async fn same_pending_snapshot_is_delivered_on_restart_and_fenced_on_restore() {
    run_delivery_processes("restore-pair").await;
}

#[tokio::test]
async fn concurrent_workers_and_restart_do_not_replay_an_uncertain_send() {
    run_delivery_processes("uncertain").await;
}

async fn run_delivery_processes(mode: &str) {
    let database = testkit::fixtures::database::ProvisionedDatabaseUrls::create_from_env(&format!(
        "worker_receipt_{}_{}",
        mode.replace('-', "_"),
        std::process::id()
    ))
    .await
    .unwrap();
    let config =
        AppConfig::from_pairs([("TANKHOR_ENV", "development"), ("TANKHOR_ADAPTERS", "real")])
            .unwrap();
    app::migrate::run_migrate(&config, Some(database.migration_url()))
        .await
        .unwrap();
    let mut command = std::process::Command::new("python3");
    command
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/support/worker_receipt.py"
        ))
        .arg(env!("CARGO_BIN_EXE_app"))
        .arg(mode)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("DATABASE_URL", database.runtime_url());
    let restored = if mode == "restore-pair" {
        let copy = testkit::fixtures::database::ProvisionedDatabaseUrls::create_from_env(&format!(
            "worker_restored_{}",
            std::process::id()
        ))
        .await
        .unwrap();
        command
            .env("SNAPSHOT_OWNER_URL", database.migration_url())
            .env("RESTORED_OWNER_URL", copy.migration_url())
            .env("RESTORED_RUNTIME_URL", copy.runtime_url());
        Some(copy)
    } else {
        None
    };
    let result = command.status().unwrap();
    if let Some(copy) = restored {
        copy.drop_database().await.unwrap();
    }
    database.drop_database().await.unwrap();
    assert!(
        result.success(),
        "separate real worker must deliver the committed intent"
    );
}

fn fake_config() -> AppConfig {
    AppConfig::from_pairs([("TANKHOR_ENV", "development"), ("TANKHOR_ADAPTERS", "fake")]).unwrap()
}

fn seed_due(composition: &WorkerComposition) -> PublicationId {
    let scheduler = id::<AdminId>(1);
    let approver = id::<AdminId>(2);
    let change = id::<ChangeId>(3);
    let baseline = id::<VersionId>(4);
    let schedule = ScheduledTime::authorized_execution(
        now() - time::Duration::hours(1),
        "Asia/Tehran".to_owned(),
    );
    let draft = ChangeDraft::new(
        change,
        ChangeSubject::Setting(SettingKey::UploadMaxMb),
        baseline,
        scheduler,
    )
    .append_revision(
        ChangeRevision::new(
            id::<RevisionId>(5),
            change,
            1,
            ChangeValue::Number(20),
            Some(schedule.clone()),
            scheduler,
            now(),
        ),
        None,
    )
    .unwrap();
    let report = PreviewReport::new(
        id::<PreviewId>(6),
        &draft,
        scheduler,
        ImpactProvenance::new("upload-policy/v1", "upload-ledger", now()).unwrap(),
        EffectRule::new("preserve-stored/validate-new-only").unwrap(),
        vec![PopulationEvidence::known("stored-uploads", 0)],
    )
    .unwrap();
    let approval = Approval::new(id::<ApprovalId>(7), approver, &report, now()).unwrap();
    let publication = id::<PublicationId>(8);
    let scheduler_state = AdminState::new(scheduler, Eligibility::Active, SecurityEpoch::new(0));
    let request = PublicationRequest::new_scheduled(
        publication,
        &scheduler_state,
        &draft,
        &approval,
        &report,
        baseline,
        &schedule,
        None,
    )
    .unwrap();
    let version = SettingVersion::new(
        baseline,
        SettingKey::UploadMaxMb,
        SettingValue::Number(15),
        scheduler,
        now(),
    )
    .unwrap();
    composition.store().seed(|state| {
        state.admins.insert(scheduler, scheduler_state);
        state.admins.insert(
            approver,
            AdminState::new(approver, Eligibility::Active, SecurityEpoch::new(0)),
        );
        state
            .settings
            .insert(SettingKey::UploadMaxMb, SettingRecord::new(version.clone()));
        state
            .setting_history
            .insert(SettingKey::UploadMaxMb, vec![version]);
        state.changes.insert(change, draft);
        state.previews.insert(report.id(), report);
        state.approvals.insert(approval.id(), approval);
        state.publications.insert(publication, request);
    });
    publication
}

fn set_scheduler(composition: &WorkerComposition, eligibility: Eligibility, epoch: u64) {
    let scheduler = id::<AdminId>(1);
    composition.store().seed(|state| {
        state.admins.insert(
            scheduler,
            AdminState::new(scheduler, eligibility, SecurityEpoch::new(epoch)),
        );
    });
}

#[tokio::test]
async fn app_worker_selects_real_or_fake_dependencies_and_recovers_due_work() {
    assert_eq!(
        AppConfig::from_pairs([("TANKHOR_ENV", "production"), ("TANKHOR_ADAPTERS", "fake"),])
            .unwrap_err(),
        ConfigError::ProductionRejectsFakeAdapters
    );
    let real =
        app::worker::compose_real_worker("postgres://tankhor_runtime:restricted@localhost/tankhor")
            .unwrap();
    assert_eq!(real.backend(), BackendGroup::Real);

    let active = app::worker::compose_worker(&fake_config()).unwrap();
    assert_eq!(active.backend(), BackendGroup::Fake);
    let publication = seed_due(&active);
    assert_eq!(active.run_once().await.unwrap(), 1);
    assert_eq!(active.run_once().await.unwrap(), 0);
    let state = active.store().try_read_committed().unwrap();
    let completed = &state.publications[&publication];
    assert_eq!(completed.state(), PublicationState::Completed);
    assert_eq!(completed.scheduling_admin_id(), id::<AdminId>(1));
    assert_eq!(completed.approver_id(), id::<AdminId>(2));
    let published: Vec<_> = state
        .audit_entries
        .values()
        .filter(|entry| entry.action() == AuditAction::Published)
        .collect();
    assert_eq!(published.len(), 1);
    assert_eq!(published[0].actor(), Actor::Admin(id(1)));
    assert_eq!(published[0].metadata().approver(), Some(id(2)));
    assert_eq!(
        published[0].metadata().executor(),
        Some(Executor::SystemWorker)
    );
    drop(state);

    // Deactivated, revoked, reactivated-with-new-epoch and restored-with-new-epoch
    // schedules are terminal and never re-enter due-work selection.
    for (eligibility, epoch) in [
        (Eligibility::Deactivated, 1),
        (Eligibility::Revoked, 1),
        (Eligibility::Active, 1),
        (Eligibility::Recovering, 1),
    ] {
        let composition = app::worker::compose_worker(&fake_config()).unwrap();
        let publication = seed_due(&composition);
        set_scheduler(&composition, eligibility, epoch);
        assert_eq!(composition.run_once().await.unwrap(), 0);
        assert_eq!(composition.run_once().await.unwrap(), 0);
        let state = composition.store().try_read_committed().unwrap();
        assert_eq!(
            state.publications[&publication].state(),
            PublicationState::Cancelled
        );
        let cancellations: Vec<_> = state
            .audit_entries
            .values()
            .filter(|entry| entry.action() == AuditAction::ScheduledCancelled)
            .collect();
        assert_eq!(cancellations.len(), 1);
        assert_eq!(cancellations[0].actor(), Actor::Admin(id(1)));
        assert_eq!(cancellations[0].metadata().approver(), Some(id(2)));
        assert_eq!(
            cancellations[0].metadata().executor(),
            Some(Executor::SystemWorker)
        );
    }
}
