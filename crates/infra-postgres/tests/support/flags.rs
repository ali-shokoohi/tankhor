//! T463: real flag workflow fixture over the runtime pool; no fake passing evidence.

#![allow(dead_code)]

use admin::{
    application::{
        approve::{Approve, ApproveInput},
        get_change_publications::{GetChangePublications, GetChangePublicationsInput},
        preview::{Preview, PreviewEvidence, PreviewInput},
        publish::{Publish, PublishInput},
        save_draft::{SaveDraft, SaveDraftInput, ScheduleInput},
        schedule_publish::{SchedulePublish, SchedulePublishInput},
        scheduled_publish::ScheduledPublish,
    },
    domain::{
        audit::ReasonCode,
        change_approval::Approval,
        change_preview::PreviewReport,
        change_revision::{ChangeDraft, ChangeSubject, ChangeValue},
        flag::{FlagKey, launch_flags},
        flag_readiness::{
            CapabilityEvidence, CapabilityEvidenceSource, ControlledCapabilityEvidence,
        },
        publication::{PublicationRequest, PublicationState},
    },
    ports::flag_repository::FlagRepository,
};
use kernel::{
    error::DomainError,
    ports::unit_of_work::{TransactionMode, UnitOfWork},
};

use super::settings::{RealSettingsFixture, creator_session};

const SCHEDULED_LOCAL: &str = "2026-06-01T15:30";
const SCHEDULED_ZONE: &str = "Asia/Tehran";

pub struct RealFlagFixture {
    pub base: RealSettingsFixture,
    controlled: Option<(ControlledCapabilityEvidence, CapabilityEvidenceSource)>,
}

impl RealFlagFixture {
    /// Connects the restricted runtime pool, seeds admins and the registered
    /// flags, and requires the immutable registry (six keys, all OFF) before use.
    pub async fn prepare(database: testkit::fixtures::database::FixtureDatabase) -> Self {
        Self::prepare_with(database, None).await
    }

    /// Same fixture, but the services share one controlled typed evidence source.
    pub async fn prepare_controlled(
        database: testkit::fixtures::database::FixtureDatabase,
    ) -> Self {
        Self::prepare_with(database, Some(ControlledCapabilityEvidence::new())).await
    }

    /// Replaces the controlled evidence for `key`; only valid on a controlled fixture.
    pub fn set_evidence_with_source(
        &self,
        key: FlagKey,
        evidence: CapabilityEvidence,
        source: &'static str,
    ) {
        self.controlled
            .as_ref()
            .expect("controlled fixture")
            .0
            .set_with_source(key, evidence, source);
    }

    /// Replaces the controlled evidence for `key`; only valid on a controlled fixture.
    pub fn set_evidence(&self, key: FlagKey, evidence: CapabilityEvidence) {
        self.controlled
            .as_ref()
            .expect("controlled fixture")
            .0
            .set(key, evidence);
    }

    async fn prepare_with(
        database: testkit::fixtures::database::FixtureDatabase,
        controlled: Option<ControlledCapabilityEvidence>,
    ) -> Self {
        database
            .verify_migrated_and_role_separation()
            .await
            .expect("migrated fixture with role separation");
        let base = RealSettingsFixture::connect(database).await;
        base.seed_authenticated_admins().await;
        base.seed_foundation(100).await.expect("seed foundation");
        let controlled = controlled.map(|evidence| {
            let source = evidence.source();
            (evidence, source)
        });
        let fixture = Self { base, controlled };
        for key in launch_flags().iter().map(|flag| flag.key()) {
            assert!(
                !fixture.live_value(key).await,
                "{} seeded OFF",
                key.as_str()
            );
            assert_eq!(fixture.history_len(key).await, 1);
        }
        assert_eq!(
            launch_flags().len(),
            fixture.flag_count().await,
            "registry holds exactly the six launch flags"
        );
        fixture
    }

    fn capabilities(&self) -> &CapabilityEvidenceSource {
        match &self.controlled {
            Some((_, source)) => source,
            None => CapabilityEvidenceSource::registered(),
        }
    }

    pub async fn flag_count(&self) -> usize {
        let services = &self.base.services;
        let mut tx = services.uow.begin(TransactionMode::ReadOnly).await.unwrap();
        let flags = services.flags.list(&mut tx).await.unwrap();
        services.uow.commit(tx).await.unwrap();
        flags.len()
    }

    pub async fn live_value(&self, key: FlagKey) -> bool {
        let services = &self.base.services;
        let mut tx = services.uow.begin(TransactionMode::ReadOnly).await.unwrap();
        let record = services.flags.get(&mut tx, key).await.unwrap().unwrap();
        services.uow.commit(tx).await.unwrap();
        record.version().value()
    }

    pub async fn history_len(&self, key: FlagKey) -> usize {
        let services = &self.base.services;
        let mut tx = services.uow.begin(TransactionMode::ReadOnly).await.unwrap();
        let history = services.flags.history(&mut tx, key, 100).await.unwrap();
        services.uow.commit(tx).await.unwrap();
        history.len()
    }

    pub async fn publication_count(&self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM publication_requests")
            .fetch_one(self.base.services.uow.pool())
            .await
            .expect("count publication requests")
    }

    pub async fn publication_states(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT state::text FROM publication_requests ORDER BY id")
            .fetch_all(self.base.services.uow.pool())
            .await
            .expect("read publication states")
    }

    /// Fresh authorized read of the persisted publications for a change (T464 read model).
    pub async fn change_publications(
        &self,
        draft: &ChangeDraft,
        actor: admin::domain::auth_state::BindingDigest,
    ) -> Result<Vec<PublicationRequest>, DomainError> {
        let s = &self.base.services;
        GetChangePublications {
            uow: &s.uow,
            sessions: &s.sessions,
            admins: &s.admins,
            publications: &s.publications,
            clock: &s.clock,
        }
        .execute(GetChangePublicationsInput {
            actor,
            change: draft.id().to_string(),
        })
        .await
    }

    pub async fn schedule(
        &self,
        draft: &ChangeDraft,
        approval: &Approval,
    ) -> Result<PublicationRequest, DomainError> {
        let s = &self.base.services;
        SchedulePublish {
            uow: &s.uow,
            sessions: &s.sessions,
            admins: &s.admins,
            settings: &s.settings,
            flags: &s.flags,
            changes: &s.changes,
            publications: &s.publications,
            audit: &s.audit,
            clock: &s.clock,
            ids: &s.ids,
            capabilities: self.capabilities(),
        }
        .execute(SchedulePublishInput {
            actor: creator_session(),
            change: draft.id().to_string(),
            approval: approval.id().to_string(),
            local_time: SCHEDULED_LOCAL.to_owned(),
            zone: Some(SCHEDULED_ZONE.to_owned()),
            reschedules: None,
        })
        .await
    }

    pub async fn run_scheduled(
        &self,
        request: &PublicationRequest,
    ) -> Result<PublicationState, DomainError> {
        let s = &self.base.services;
        ScheduledPublish {
            uow: &s.uow,
            admins: &s.admins,
            settings: &s.settings,
            flags: &s.flags,
            changes: &s.changes,
            publications: &s.publications,
            audit: &s.audit,
            clock: &s.clock,
            ids: &s.ids,
            capabilities: self.capabilities(),
        }
        .execute(request.id())
        .await
        .map(|publication| publication.state())
    }

    pub async fn save_scheduled_draft(&self, key: FlagKey) -> Result<ChangeDraft, DomainError> {
        self.save_draft(
            key,
            Some(ScheduleInput {
                local: SCHEDULED_LOCAL.to_owned(),
                zone: Some(SCHEDULED_ZONE.to_owned()),
            }),
        )
        .await
    }

    pub async fn save_enable_draft(&self, key: FlagKey) -> Result<ChangeDraft, DomainError> {
        self.save_draft(key, None).await
    }

    async fn save_draft(
        &self,
        key: FlagKey,
        schedule: Option<ScheduleInput>,
    ) -> Result<ChangeDraft, DomainError> {
        let s = &self.base.services;
        SaveDraft {
            uow: &s.uow,
            sessions: &s.sessions,
            admins: &s.admins,
            settings: &s.settings,
            flags: &s.flags,
            changes: &s.changes,
            audit: &s.audit,
            clock: &s.clock,
            ids: &s.ids,
        }
        .execute(SaveDraftInput {
            actor: creator_session(),
            change: None,
            subject: ChangeSubject::Flag(key),
            value: ChangeValue::Boolean(true),
            reason: ReasonCode::DraftChange,
            expected_head: None,
            schedule,
        })
        .await
    }

    pub async fn preview(&self, draft: &ChangeDraft) -> Result<PreviewReport, DomainError> {
        let s = &self.base.services;
        Preview {
            uow: &s.uow,
            sessions: &s.sessions,
            admins: &s.admins,
            settings: &s.settings,
            flags: &s.flags,
            changes: &s.changes,
            audit: &s.audit,
            clock: &s.clock,
            ids: &s.ids,
            capabilities: self.capabilities(),
        }
        .execute(PreviewInput {
            actor: creator_session(),
            change: draft.id().to_string(),
            revision: draft.head().unwrap().to_string(),
            evidence: PreviewEvidence::None,
        })
        .await
        .map(|outcome| outcome.report)
    }

    pub async fn approve(
        &self,
        draft: &ChangeDraft,
        report: &PreviewReport,
    ) -> Result<Approval, DomainError> {
        let s = &self.base.services;
        Approve {
            uow: &s.uow,
            sessions: &s.sessions,
            admins: &s.admins,
            settings: &s.settings,
            flags: &s.flags,
            changes: &s.changes,
            audit: &s.audit,
            clock: &s.clock,
            ids: &s.ids,
            capabilities: self.capabilities(),
        }
        .execute(ApproveInput {
            actor: creator_session(),
            change: draft.id().to_string(),
            preview: report.id().to_string(),
        })
        .await
    }

    pub async fn publish(
        &self,
        draft: &ChangeDraft,
        approval: &Approval,
    ) -> Result<PublicationState, DomainError> {
        let s = &self.base.services;
        Publish {
            uow: &s.uow,
            sessions: &s.sessions,
            admins: &s.admins,
            settings: &s.settings,
            flags: &s.flags,
            changes: &s.changes,
            publications: &s.publications,
            audit: &s.audit,
            clock: &s.clock,
            ids: &s.ids,
            capabilities: self.capabilities(),
        }
        .execute(PublishInput {
            actor: creator_session(),
            change: draft.id().to_string(),
            approval: approval.id().to_string(),
            urgent: true,
        })
        .await
        .map(|publication| publication.state())
    }

    pub async fn close(self) {
        self.base.close().await;
    }
}
