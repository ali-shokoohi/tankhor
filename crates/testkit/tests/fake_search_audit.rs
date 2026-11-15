//! T412: typed audit filters and deterministic same-time keyset pagination on fakes.
use admin::{
    application::search_audit::{SearchAudit, SearchAuditInput},
    domain::audit::{
        Actor, AuditAction, AuditEntry, AuditInput, AuditMetadata, Factor, ReasonCode, Subject,
    },
    ports::session_store::SessionRecord,
};
use testkit::fakes::{
    admin_repository::FakeAdminRepository, audit_repository::FakeAuditRepository,
    clock::FixedClock, session_store::FakeSessionStore, store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};
use time::Duration;

#[path = "support/list_admins_fixture.rs"]
mod fixture;

fn entry(n: u8) -> AuditEntry {
    let admin = fixture::admin(1).id();
    AuditEntry::try_from(AuditInput {
        id: format!("019a53a0-0000-7000-8000-{n:012}").parse().unwrap(),
        event_key: format!("019a53a0-0001-7000-8000-{n:012}").parse().unwrap(),
        actor: Some(Actor::Admin(admin)),
        action: Some(AuditAction::SignedIn),
        subject: Some(Subject::Admin(admin)),
        occurred_at: Some(fixture::now()),
        reason: Some(ReasonCode::Authentication),
        metadata: AuditMetadata::Factor(Factor::Passkey),
    })
    .unwrap()
}

#[tokio::test]
async fn admin_can_search_foundation_audit() {
    let store = FakeStore::new();
    let uow = FakeUnitOfWork::new(store.clone());
    let admins = FakeAdminRepository::new(store.clone());
    let sessions = FakeSessionStore::new(store.clone());
    let audits = FakeAuditRepository::new(store.clone());
    store.seed(|state| {
        state
            .admins
            .insert(fixture::admin(1).id(), fixture::admin(1));
        state.admin_sessions.insert(
            *fixture::digest().as_bytes(),
            SessionRecord {
                digest: fixture::digest(),
                state: fixture::session(true),
            },
        );
        for n in 1..=3 {
            state.audit_entries.insert(entry(n).id(), entry(n));
        }
    });
    let before = store.try_read_committed().unwrap();
    let service = SearchAudit {
        uow: &uow,
        admins: &admins,
        sessions: &sessions,
        audits: &audits,
        clock: &FixedClock::new(fixture::now()),
    };
    let input = SearchAuditInput {
        actor: fixture::digest(),
        filter_actor: Some(Actor::Admin(fixture::admin(1).id())),
        action: Some(AuditAction::SignedIn),
        subject: Some(Subject::Admin(fixture::admin(1).id())),
        from: Some(fixture::now()),
        until: Some(fixture::now() + Duration::SECOND),
        cursor: None,
        limit: 2,
    };
    let first = service.execute(input.clone()).await.unwrap();
    assert_eq!(first.entries.len(), 2);
    let second = service
        .execute(SearchAuditInput {
            cursor: first.next.clone(),
            ..input
        })
        .await
        .unwrap();
    assert_eq!(second.entries.len(), 1);
    assert!(second.next.is_none());
    let ids = first
        .entries
        .iter()
        .chain(&second.entries)
        .map(|entry| entry.id)
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![entry(1).id(), entry(2).id(), entry(3).id()]);
    let after = store.try_read_committed().unwrap();
    assert_eq!(after.audit_entries, before.audit_entries);
    assert_eq!(after.admins, before.admins);
    assert_eq!(after.admin_sessions, before.admin_sessions);
}
