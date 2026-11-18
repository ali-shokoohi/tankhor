//! T464: `GetChangePublications` mock test — read-only, exact persisted blocked state, zero writes.
use admin::{
    application::get_change_publications::{GetChangePublications, GetChangePublicationsInput},
    domain::publication::{PublicationBlockedReason, PublicationState},
    ports::{
        admin_repository::MockAdminRepository, publication_repository::MockPublicationRepository,
        session_store::MockSessionStore,
    },
};
use kernel::{
    ids::{ChangeId, PublicationId},
    ports::{
        clock::MockClock,
        unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
    },
};
use time::macros::datetime;

#[path = "support/settings_fixture.rs"]
mod fixture;

fn publication_id() -> PublicationId {
    fixture::id(200)
}

fn make_blocked_request() -> admin::domain::publication::PublicationRequest {
    let schedule = admin::domain::scheduled_time::ScheduledTime::authorized_execution(
        datetime!(2026-06-01 12:00 UTC),
        "Asia/Tehran".to_owned(),
    );
    let draft = {
        use admin::domain::change_revision::{
            ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue,
        };
        use admin::domain::settings::SettingKey;
        ChangeDraft::new(
            fixture::id(100),
            ChangeSubject::Setting(SettingKey::UploadMaxMb),
            fixture::id(104),
            fixture::admin().id(),
        )
        .append_revision(
            ChangeRevision::new(
                fixture::id(101),
                fixture::id(100),
                1,
                ChangeValue::Number(20),
                Some(schedule.clone()),
                fixture::admin().id(),
                fixture::now(),
            ),
            None,
        )
        .unwrap()
    };
    let report = {
        use admin::domain::change_preview::{
            EffectRule, ImpactProvenance, PopulationEvidence, PreviewReport,
        };
        PreviewReport::new(
            fixture::id(102),
            &draft,
            fixture::admin().id(),
            ImpactProvenance::new("upload-policy/v1", "upload-ledger", fixture::now()).unwrap(),
            EffectRule::new("preserve-stored/validate-new-only").unwrap(),
            vec![PopulationEvidence::known("stored-uploads", 0)],
        )
        .unwrap()
    };
    let approval = admin::domain::change_approval::Approval::new(
        fixture::id(103),
        fixture::id(50),
        &report,
        fixture::now(),
    )
    .unwrap();
    let mut req = admin::domain::publication::PublicationRequest::new_scheduled(
        publication_id(),
        &fixture::admin(),
        &draft,
        &approval,
        &report,
        fixture::id(104),
        &schedule,
        None,
    )
    .unwrap();
    req.mark_blocked(PublicationBlockedReason::CapabilityNotDelivered)
        .unwrap();
    req
}

#[tokio::test]
async fn get_change_publications_returns_persisted_blocked_reason_without_writes() {
    let store = StoreId::new();
    let mut uow = MockUnitOfWork::new();
    uow.expect_begin().once().returning(move |mode| {
        assert_eq!(mode, TransactionMode::ReadOnly);
        Ok(TxHandle::new(store, mode, ()))
    });
    uow.expect_commit().once().returning(|_| Ok(()));

    let mut sessions = MockSessionStore::new();
    sessions
        .expect_lookup()
        .once()
        .returning(|_, _| Ok(Some(fixture::session())));

    let mut admins = MockAdminRepository::new();
    admins
        .expect_get()
        .once()
        .returning(|_, _| Ok(Some(fixture::admin())));

    let mut clock = MockClock::new();
    clock.expect_now().once().returning(|| Ok(fixture::now()));

    let blocked = make_blocked_request();
    let change: ChangeId = fixture::id(100);
    let mut publications = MockPublicationRepository::new();
    publications
        .expect_for_change()
        .once()
        .withf(move |_, id| *id == change)
        .return_once(move |_, _| Ok(vec![blocked]));

    let service = GetChangePublications {
        uow: &uow,
        sessions: &sessions,
        admins: &admins,
        publications: &publications,
        clock: &clock,
    };
    let result = service
        .execute(GetChangePublicationsInput {
            actor: fixture::digest(),
            change: change.to_string(),
        })
        .await
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].id(), publication_id());
    assert_eq!(result[0].state(), PublicationState::Blocked);
    assert_eq!(
        result[0].blocked_reason(),
        Some(PublicationBlockedReason::CapabilityNotDelivered)
    );
}
