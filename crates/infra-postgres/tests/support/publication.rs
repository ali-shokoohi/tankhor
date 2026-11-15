//! T395: Real publication integration fixture with independent connections,
//! deterministic time/evidence controls, and fault injection.

#![allow(dead_code)]

use std::str::FromStr;

use admin::{
    domain::{
        admin_state::{AdminState, Eligibility, Invalidation, SecurityEpoch},
        audit::Factor,
        auth_state::BindingDigest,
        change_approval::Approval,
        change_preview::{EffectRule, ImpactProvenance, PopulationEvidence, PreviewReport},
        change_revision::{ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue},
        publication::PublicationRequest,
        scheduled_time::ScheduledTime,
        session_state::{SessionInput, SessionState},
        settings::{SettingKey, SettingValue},
    },
    ports::{
        admin_repository::{AdminRepository, IdentityDigest},
        change_repository::ChangeRepository,
        publication_repository::PublicationRepository,
        session_store::{SessionRecord, SessionStore},
        settings_repository::{SettingVersion, SettingsRepository},
    },
};
use infra_postgres::{
    admin_repository::PostgresAdminRepository, audit_repository::PostgresAuditRepository,
    change_repository::PostgresChangeRepository, flag_repository::PostgresFlagRepository,
    publication_repository::PostgresPublicationRepository, session_store::PostgresSessionStore,
    settings_repository::PostgresSettingsRepository, unit_of_work::PostgresUnitOfWork,
};
use kernel::{
    ids::{
        AdminId, ApprovalId, ChangeId, PreviewId, PublicationId, RevisionId, SessionId, VersionId,
    },
    ports::unit_of_work::{TransactionMode, UnitOfWork},
};
use testkit::fixtures::database::FixtureDatabase;
use time::{Duration, OffsetDateTime, macros::datetime};

pub fn now() -> OffsetDateTime {
    datetime!(2026-01-01 00:00 UTC)
}

pub fn id<T: FromStr>(n: u16) -> T {
    format!("019a53a0-5100-7000-8000-{n:012x}")
        .parse()
        .ok()
        .expect("valid v7 fixture id")
}

pub fn scheduler_admin() -> AdminId {
    id(1)
}

pub fn approver_admin() -> AdminId {
    id(3)
}

pub fn second_scheduler() -> AdminId {
    id(4)
}

pub struct RealPublicationFixture {
    pub database: FixtureDatabase,
    pub uow: PostgresUnitOfWork,
    pub foreign_uow: PostgresUnitOfWork,
    pub admins: PostgresAdminRepository,
    pub settings: PostgresSettingsRepository,
    pub flags: PostgresFlagRepository,
    pub changes: PostgresChangeRepository,
    pub audits: PostgresAuditRepository,
}

impl RealPublicationFixture {
    pub async fn connect(database: FixtureDatabase) -> Self {
        database
            .verify_migrated_and_role_separation()
            .await
            .expect("migrated fixture with role separation");
        let uow = PostgresUnitOfWork::new(database.connect_runtime_pool(4).await.unwrap());
        let foreign_uow = PostgresUnitOfWork::new(database.connect_runtime_pool(1).await.unwrap());
        let admins = PostgresAdminRepository::new(uow.clone());
        let settings = PostgresSettingsRepository::new(uow.clone());
        let flags = PostgresFlagRepository::new(uow.clone());
        let changes = PostgresChangeRepository::new(uow.clone());
        let audits = PostgresAuditRepository::new(uow.clone());
        Self {
            database,
            uow,
            foreign_uow,
            admins,
            settings,
            flags,
            changes,
            audits,
        }
    }

    /// Seed four active admins with security epoch 0.
    pub async fn seed_admins(&self) {
        let admin_ids = [id::<AdminId>(1), id(2), id(3), id(4)];
        for (index, admin_id) in admin_ids.iter().enumerate() {
            let state = AdminState::new(*admin_id, Eligibility::Active, SecurityEpoch::new(0));
            let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();
            self.admins
                .invite(
                    &mut tx,
                    state,
                    IdentityDigest::new([0x50 + u8::try_from(index).unwrap(); 32]),
                )
                .await
                .expect("invite admin");
            self.uow.commit(tx).await.unwrap();
        }
    }

    /// Seed an authenticated session for the scheduling administrator.
    pub async fn seed_scheduler_session(&self) -> BindingDigest {
        let digest = BindingDigest::new([0x61; 32]);
        let sessions = PostgresSessionStore::new(self.uow.clone());
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        sessions
            .insert(
                &mut tx,
                SessionRecord {
                    digest: digest.clone(),
                    state: SessionState::try_from(SessionInput {
                        id: id::<SessionId>(500),
                        admin_id: scheduler_admin(),
                        epoch: SecurityEpoch::new(0),
                        primary_verified: true,
                        factor: Some(Factor::Passkey),
                        issued_at: now(),
                        expires_at: now() + Duration::minutes(30),
                        idle_timeout: Duration::minutes(15),
                    })
                    .unwrap(),
                },
            )
            .await
            .unwrap();
        self.uow.commit(tx).await.unwrap();
        digest
    }

    /// Seed a setting with a live version.
    pub async fn seed_setting(&self, key: SettingKey, value: SettingValue, version_seq: u16) {
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        let version = SettingVersion::new(
            id::<VersionId>(version_seq),
            key,
            value,
            id::<AdminId>(1),
            now(),
        )
        .expect("valid setting version");
        self.settings
            .seed(&mut tx, vec![version])
            .await
            .expect("seed setting");
        self.uow.commit(tx).await.unwrap();
    }

    /// Seed a change draft with an approved revision and preview.
    #[allow(clippy::too_many_arguments)]
    pub async fn seed_approved_change(
        &self,
        change_id: ChangeId,
        revision_id: RevisionId,
        approval_id: ApprovalId,
        preview_id: PreviewId,
        subject: ChangeSubject,
        value: ChangeValue,
        baseline: VersionId,
        scheduled_at: Option<OffsetDateTime>,
    ) {
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();

        // Create draft
        let draft = ChangeDraft::new(change_id, subject, baseline, id::<AdminId>(1))
            .append_revision(
                ChangeRevision::new(
                    revision_id,
                    change_id,
                    1,
                    value,
                    scheduled_at
                        .map(|at| ScheduledTime::authorized_execution(at, "UTC".to_owned())),
                    id::<AdminId>(1),
                    now(),
                ),
                None,
            )
            .unwrap();
        self.changes
            .create_draft(&mut tx, draft.clone())
            .await
            .expect("create draft");

        // Create preview
        let preview = PreviewReport::new(
            preview_id,
            &draft,
            id::<AdminId>(2),
            ImpactProvenance::new("publication-test-policy", "publication-test-source", now())
                .unwrap(),
            EffectRule::new("replace").unwrap(),
            vec![PopulationEvidence::known("stored-settings", 1)],
        )
        .expect("valid preview");
        self.changes
            .save_preview(&mut tx, preview.clone())
            .await
            .expect("save preview");

        // Create approval
        let approval =
            Approval::new(approval_id, id::<AdminId>(3), &preview, now()).expect("valid approval");
        self.changes
            .save_approval(&mut tx, approval)
            .await
            .expect("save approval");

        self.uow.commit(tx).await.unwrap();
    }

    /// Seed an overdue, approved scheduled publication with exact baseline identity.
    pub async fn seed_scheduled_publication(
        &self,
        sequence: u16,
        key: SettingKey,
    ) -> PublicationRequest {
        let baseline = id::<VersionId>(sequence + 10);
        let (baseline_value, changed_value) = match key {
            SettingKey::BuyerMaxPermanentPhotos => (5, 8),
            _ => (30, 14),
        };
        self.seed_setting(key, SettingValue::Number(baseline_value), sequence + 10)
            .await;
        let scheduled_at = now() - Duration::hours(1);
        self.seed_approved_change(
            id::<ChangeId>(sequence),
            id::<RevisionId>(sequence + 1),
            id::<ApprovalId>(sequence + 2),
            id::<PreviewId>(sequence + 3),
            ChangeSubject::Setting(key),
            ChangeValue::Number(changed_value),
            baseline,
            Some(scheduled_at),
        )
        .await;
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        let draft = self
            .changes
            .draft(&mut tx, id::<ChangeId>(sequence))
            .await
            .unwrap()
            .unwrap();
        let preview = self
            .changes
            .latest_preview(
                &mut tx,
                id::<ChangeId>(sequence),
                id::<RevisionId>(sequence + 1),
            )
            .await
            .unwrap()
            .unwrap();
        let approval = self
            .changes
            .approval(&mut tx, id::<ApprovalId>(sequence + 2))
            .await
            .unwrap()
            .unwrap();
        let scheduler = self
            .admins
            .get(&mut tx, scheduler_admin())
            .await
            .unwrap()
            .unwrap();
        let schedule = ScheduledTime::authorized_execution(scheduled_at, "UTC".to_owned());
        let request = PublicationRequest::new_scheduled(
            id::<PublicationId>(sequence + 4),
            &scheduler,
            &draft,
            &approval,
            &preview,
            baseline,
            &schedule,
            None,
        )
        .unwrap();
        PostgresPublicationRepository::new(self.uow.clone())
            .request_or_retry(&mut tx, request.clone())
            .await
            .unwrap();
        self.uow.commit(tx).await.unwrap();
        request
    }

    /// Deactivate an admin (advance epoch).
    pub async fn deactivate_admin(&self, admin_id: AdminId) {
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        let state = self.admins.get(&mut tx, admin_id).await.unwrap().unwrap();
        self.admins
            .invalidate_epoch(
                &mut tx,
                admin_id,
                state.epoch(),
                state.epoch().advance().unwrap(),
                Invalidation::Deactivate,
            )
            .await
            .expect("deactivate admin");
        self.uow.commit(tx).await.unwrap();
    }

    /// Revoke an admin (advance epoch).
    pub async fn revoke_admin(&self, admin_id: AdminId) {
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        let state = self.admins.get(&mut tx, admin_id).await.unwrap().unwrap();
        self.admins
            .invalidate_epoch(
                &mut tx,
                admin_id,
                state.epoch(),
                state.epoch().advance().unwrap(),
                Invalidation::Revoke,
            )
            .await
            .expect("revoke admin");
        self.uow.commit(tx).await.unwrap();
    }

    /// Reactivate an admin (advance epoch via restore).
    pub async fn reactivate_admin(&self, admin_id: AdminId) {
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        let state = self.admins.get(&mut tx, admin_id).await.unwrap().unwrap();
        self.admins
            .restore(&mut tx, admin_id, state.epoch())
            .await
            .expect("reactivate admin");
        self.uow.commit(tx).await.unwrap();
    }

    /// Install a fault trigger that rejects `audit_log` inserts.
    pub async fn install_audit_rejection(&self) {
        sqlx::raw_sql(
            "CREATE OR REPLACE FUNCTION reject_publication_audit()
             RETURNS TRIGGER LANGUAGE plpgsql SECURITY DEFINER AS $$
             BEGIN
                 RAISE EXCEPTION 'injected publication audit failure';
             END;
             $$;
             CREATE TRIGGER reject_publication_audit
             BEFORE INSERT ON audit_log
             FOR EACH ROW EXECUTE FUNCTION reject_publication_audit();",
        )
        .execute(self.database.admin_pool())
        .await
        .expect("install audit rejection trigger");
    }

    pub async fn remove_audit_rejection(&self) {
        sqlx::raw_sql("DROP TRIGGER IF EXISTS reject_publication_audit ON audit_log")
            .execute(self.database.admin_pool())
            .await
            .expect("remove audit rejection trigger");
    }

    pub async fn audit_count_for(&self, action: &str) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM audit_log WHERE action = $1")
            .bind(action)
            .fetch_one(self.uow.pool())
            .await
            .expect("count audit rows")
    }

    pub async fn close(self) {
        self.uow.pool().close().await;
        self.foreign_uow.pool().close().await;
        self.database.close().await;
    }
}
