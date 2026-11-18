use kernel::error::DomainError;
use kernel::ports::unit_of_work::{TransactionMode, TxHandle, UnitOfWork};
use testkit::contracts::audit_repository::{
    AuditRepositoryContractHarness, audit_repository_contract,
};
use testkit::fakes::audit_repository::FakeAuditRepository;
use testkit::fakes::store::FakeStore;
use testkit::fakes::unit_of_work::FakeUnitOfWork;

struct Harness {
    store: FakeStore,
    uow: FakeUnitOfWork,
    repository: FakeAuditRepository,
}

#[async_trait::async_trait]
impl AuditRepositoryContractHarness for Harness {
    type Uow = FakeUnitOfWork;
    type Repository = FakeAuditRepository;

    fn uow(&self) -> &Self::Uow {
        &self.uow
    }
    fn repository(&self) -> &Self::Repository {
        &self.repository
    }

    async fn fail_next_append(&self) -> Result<(), DomainError> {
        self.repository.fail_next_append();
        Ok(())
    }

    async fn write_companion(&self, tx: &mut TxHandle) -> Result<(), DomainError> {
        self.store.with_write(tx, |state| {
            state
                .scratch
                .insert("audit-companion".into(), "pending".into());
            Ok(())
        })
    }

    async fn companion_exists(&self, tx: &mut TxHandle) -> Result<bool, DomainError> {
        self.store.with_read(tx, |state| {
            Ok(state.scratch.contains_key("audit-companion"))
        })
    }

    async fn begin_foreign(&self) -> Result<TxHandle, DomainError> {
        FakeUnitOfWork::new(FakeStore::new())
            .begin(TransactionMode::ReadWrite)
            .await
    }

    async fn seed_historical_schedule(
        &self,
        event: admin::domain::audit::AuditEntry,
    ) -> Result<(), DomainError> {
        use admin::domain::audit::{
            AuditInput, AuditMetadata, AuditReadEntry, ScheduleEvidence, ZoneEvidence,
        };
        let AuditMetadata::Schedule(metadata) = event.metadata() else {
            panic!("schedule fixture")
        };
        let row = AuditReadEntry::historical_schedule(
            &AuditInput {
                id: event.id(),
                event_key: event.event_key(),
                actor: Some(event.actor()),
                action: Some(event.action()),
                subject: Some(event.subject()),
                occurred_at: Some(event.occurred_at()),
                reason: Some(event.reason()),
                metadata: AuditMetadata::None,
            },
            ScheduleEvidence {
                revision_id: metadata.revision_id(),
                approval_id: metadata.approval_id(),
                scheduled_at: metadata.scheduled_at().utc(),
                zone: ZoneEvidence::Unavailable,
            },
        )?;
        self.store.seed(|state| {
            state.historical_audit_entries.insert(row.id(), row);
        });
        Ok(())
    }
}

#[tokio::test]
async fn audit_repository_fake_passes_contract() {
    let store = FakeStore::new();
    let harness = Harness {
        uow: FakeUnitOfWork::new(store.clone()),
        repository: FakeAuditRepository::new(store.clone()),
        store,
    };
    audit_repository_contract(&harness).await;
}

#[tokio::test]
async fn scheduled_zone_round_trips_and_retries_exactly() {
    let store = FakeStore::new();
    let harness = Harness {
        uow: FakeUnitOfWork::new(store.clone()),
        repository: FakeAuditRepository::new(store.clone()),
        store,
    };
    testkit::contracts::audit_repository::scheduled_zone_contract(&harness).await;
}

#[tokio::test]
async fn historical_zone_preserves_pagination_and_rejects_unverified_retry() {
    let store = FakeStore::new();
    let harness = Harness {
        uow: FakeUnitOfWork::new(store.clone()),
        repository: FakeAuditRepository::new(store.clone()),
        store,
    };
    testkit::contracts::audit_repository::historical_zone_contract(&harness).await;
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn historical_zone_recovery_requires_exact_revision_approval_and_time() {
    use admin::domain::{
        audit::*, change_approval::Approval, change_preview::*, change_revision::*,
        scheduled_time::ScheduledTime, settings::SettingKey,
    };
    use admin::ports::audit_repository::{AuditFilter, AuditQuery, AuditRepository};
    use time::{Duration, OffsetDateTime};
    fn id<T: std::str::FromStr>(n: u16) -> T {
        format!("019a53a0-0000-7000-8000-{n:012x}")
            .parse()
            .ok()
            .unwrap()
    }
    for case in 0..8 {
        let store = FakeStore::new();
        let h = Harness {
            uow: FakeUnitOfWork::new(store.clone()),
            repository: FakeAuditRepository::new(store.clone()),
            store,
        };
        let at = OffsetDateTime::UNIX_EPOCH + Duration::DAY;
        let schedule =
            ScheduledTime::authorized_execution(at + Duration::HOUR, "Europe/Berlin".into());
        let draft = ChangeDraft::new(
            id(1),
            ChangeSubject::Setting(SettingKey::UploadMaxMb),
            id(2),
            id(3),
        )
        .append_revision(
            ChangeRevision::new(
                id(4),
                id(1),
                1,
                ChangeValue::Number(20),
                Some(schedule.clone()),
                id(3),
                at - Duration::MINUTE,
            ),
            None,
        )
        .unwrap();
        let report_draft = if case == 7 {
            ChangeDraft::new(id(1), draft.subject(), id(2), id(3))
                .append_revision(
                    ChangeRevision::new(
                        id(4),
                        id(1),
                        1,
                        ChangeValue::Number(19),
                        Some(schedule.clone()),
                        id(3),
                        at - Duration::MINUTE,
                    ),
                    None,
                )
                .unwrap()
        } else {
            draft.clone()
        };
        let report = PreviewReport::new(
            id(5),
            &report_draft,
            id(6),
            ImpactProvenance::new(
                "policy",
                "source",
                if case == 6 { at + Duration::SECOND } else { at },
            )
            .unwrap(),
            EffectRule::new("unchanged").unwrap(),
            vec![],
        )
        .unwrap();
        let approval = Approval::new(
            id(7),
            id(6),
            &report,
            if case == 5 { at + Duration::SECOND } else { at },
        )
        .unwrap();
        // The current head has a different zone. It must never replace the exact historical revision.
        let advanced = draft
            .append_revision(
                ChangeRevision::new(
                    id(8),
                    id(1),
                    2,
                    ChangeValue::Number(21),
                    Some(ScheduledTime::authorized_execution(
                        schedule.utc(),
                        "Asia/Tehran".into(),
                    )),
                    id(3),
                    at + Duration::SECOND,
                ),
                Some(id(4)),
            )
            .unwrap();
        h.store.seed(|state| {
            state.changes.insert(advanced.id(), advanced);
            state.approvals.insert(approval.id(), approval);
        });
        let event = AuditEntry::try_from(AuditInput {
            id: id(10),
            event_key: id(11),
            actor: Some(Actor::Admin(id(9))),
            action: Some(AuditAction::Scheduled),
            subject: Some(Subject::Change(if case == 1 { id(99) } else { id(1) })),
            occurred_at: Some(at),
            reason: Some(ReasonCode::ChangeScheduled),
            metadata: AuditMetadata::Schedule(ScheduleMetadata::new(
                if case == 2 { id(8) } else { id(4) },
                if case == 3 { id(99) } else { id(7) },
                ScheduledTime::authorized_execution(
                    schedule.utc()
                        + if case == 4 {
                            Duration::SECOND
                        } else {
                            Duration::ZERO
                        },
                    "Europe/Berlin".into(),
                ),
            )),
        })
        .unwrap();
        h.seed_historical_schedule(event.clone()).await.unwrap();
        let mut tx = h.uow.begin(TransactionMode::ReadOnly).await.unwrap();
        let page = h
            .repository
            .search(
                &mut tx,
                AuditQuery::new(
                    AuditFilter::new(None, None, None, None, None).unwrap(),
                    None,
                    1,
                )
                .unwrap(),
            )
            .await
            .unwrap();
        h.uow.commit(tx).await.unwrap();
        let AuditMetadata::Schedule(metadata) = page.entries[0].metadata() else {
            panic!("missing schedule")
        };
        if case == 0 {
            assert_eq!(
                metadata.zone,
                ZoneEvidence::Known(AuditZone::parse("Europe/Berlin".into()).unwrap()),
                "exact immutable revision must recover its original zone"
            );
            let mut tx = h.uow.begin(TransactionMode::ReadWrite).await.unwrap();
            h.repository
                .append(&mut tx, event.clone())
                .await
                .expect("proven identical historical retry");
            h.uow.commit(tx).await.unwrap();
        } else {
            assert_eq!(
                metadata.zone,
                ZoneEvidence::Unavailable,
                "mismatched evidence case {case}"
            );
        }
        assert_eq!(page.entries[0].actor(), event.actor());
        assert!(
            h.store
                .try_read_committed()
                .unwrap()
                .audit_entries
                .is_empty()
        );
    }
}
