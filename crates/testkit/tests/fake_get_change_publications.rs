//! T464: `GetChangePublications` fake test — persisted blocked state, authorisation, zero writes.
use admin::{
    application::get_change_publications::{GetChangePublications, GetChangePublicationsInput},
    domain::{
        publication::{PublicationBlockedReason, PublicationState},
        scheduled_time::ScheduledTime,
    },
    ports::session_store::SessionRecord,
};
use testkit::fakes::{
    admin_repository::FakeAdminRepository, clock::FixedClock,
    publication_repository::FakePublicationRepository, session_store::FakeSessionStore,
    store::FakeStore, unit_of_work::FakeUnitOfWork,
};
use time::macros::datetime;

#[path = "support/settings_fixture.rs"]
mod fixture;

struct Harness {
    store: FakeStore,
    uow: FakeUnitOfWork,
    admins: FakeAdminRepository,
    sessions: FakeSessionStore,
    publications: FakePublicationRepository,
    clock: FixedClock,
}

impl Harness {
    fn new() -> Self {
        let store = FakeStore::new();
        store.seed(|state| {
            state.admins.insert(fixture::admin().id(), fixture::admin());
            state.admin_sessions.insert(
                *fixture::digest().as_bytes(),
                SessionRecord {
                    digest: fixture::digest(),
                    state: fixture::session(),
                },
            );
        });
        Self {
            uow: FakeUnitOfWork::new(store.clone()),
            admins: FakeAdminRepository::new(store.clone()),
            sessions: FakeSessionStore::new(store.clone()),
            publications: FakePublicationRepository::new(store.clone()),
            clock: FixedClock::new(fixture::now()),
            store,
        }
    }

    fn service(&self) -> GetChangePublications<'_> {
        GetChangePublications {
            uow: &self.uow,
            sessions: &self.sessions,
            admins: &self.admins,
            publications: &self.publications,
            clock: &self.clock,
        }
    }
}

fn make_blocked_publication() -> admin::domain::publication::PublicationRequest {
    let schedule = ScheduledTime::authorized_execution(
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
        fixture::id(200),
        &fixture::admin(),
        &draft,
        &approval,
        &report,
        fixture::id(104),
        &schedule,
        None,
    )
    .unwrap();
    req.mark_blocked(PublicationBlockedReason::StaleBaseline)
        .unwrap();
    req
}

#[tokio::test]
async fn get_change_publications_returns_only_the_changes_blocked_state_without_writes() {
    let harness = Harness::new();
    let blocked = make_blocked_publication();
    let pub_id = blocked.id();
    harness.store.seed(|state| {
        state.publications.insert(pub_id, blocked);
    });

    let result = harness
        .service()
        .execute(GetChangePublicationsInput {
            actor: fixture::digest(),
            change: fixture::id::<kernel::ids::ChangeId>(100).to_string(),
        })
        .await
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].state(), PublicationState::Blocked);
    assert_eq!(
        result[0].blocked_reason(),
        Some(PublicationBlockedReason::StaleBaseline)
    );

    let other = harness
        .service()
        .execute(GetChangePublicationsInput {
            actor: fixture::digest(),
            change: fixture::id::<kernel::ids::ChangeId>(999).to_string(),
        })
        .await
        .unwrap();
    assert!(other.is_empty());

    let denied = harness
        .service()
        .execute(GetChangePublicationsInput {
            actor: admin::domain::auth_state::BindingDigest::new([9; 32]),
            change: fixture::id::<kernel::ids::ChangeId>(100).to_string(),
        })
        .await
        .unwrap_err();
    assert_eq!(denied.code(), kernel::error::ErrorCode::PermissionDenied);

    let store = harness.store.try_read_committed().unwrap();
    assert!(
        store.audit_entries.is_empty(),
        "read-only must not write audits"
    );
}
