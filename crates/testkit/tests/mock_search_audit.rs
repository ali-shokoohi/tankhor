//! T411: audit search authorizes the current administrator before any protected read.
use admin::{
    application::search_audit::{SearchAudit, SearchAuditInput},
    domain::audit::{
        Actor, AuditAction, AuditEntry, AuditInput, AuditMetadata, Factor, ReasonCode, Subject,
    },
    ports::{
        admin_repository::MockAdminRepository,
        audit_repository::{AuditCursor, AuditPage, MockAuditRepository},
        session_store::MockSessionStore,
    },
};
use kernel::ports::{
    clock::MockClock,
    unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
};
use std::{
    str::FromStr,
    sync::{Arc, Mutex},
};
use time::{Duration, OffsetDateTime};

#[path = "support/list_admins_fixture.rs"]
mod fixture;

fn entry() -> AuditEntry {
    let admin = fixture::admin(1).id();
    AuditEntry::try_from(AuditInput {
        id: FromStr::from_str("019a53a0-0000-7000-8000-000000000020").unwrap(),
        event_key: FromStr::from_str("019a53a0-0000-7000-8000-000000000021").unwrap(),
        actor: Some(Actor::Admin(admin)),
        action: Some(AuditAction::SignedIn),
        subject: Some(Subject::Admin(admin)),
        occurred_at: Some(fixture::now()),
        reason: Some(ReasonCode::Authentication),
        metadata: AuditMetadata::Factor(Factor::Totp),
    })
    .unwrap()
}

#[tokio::test]
async fn audit_search_authorizes_before_read_and_never_writes() {
    for scenario in [
        "valid",
        "incomplete",
        "missing_session",
        "missing_admin",
        "cursor",
        "limit",
    ] {
        drive(scenario).await;
    }
}

#[tokio::test]
async fn search_projects_known_schedule_zone_evidence_without_writes() {
    drive("schedule").await;
}

fn scheduled_entry() -> AuditEntry {
    let mut input = AuditInput {
        id: entry().id(),
        event_key: entry().event_key(),
        actor: Some(entry().actor()),
        action: Some(AuditAction::Scheduled),
        subject: Some(Subject::Change(
            "019a53a0-0000-7000-8000-000000000030".parse().unwrap(),
        )),
        occurred_at: Some(fixture::now()),
        reason: Some(ReasonCode::ChangeScheduled),
        metadata: AuditMetadata::None,
    };
    input.metadata = AuditMetadata::Schedule(admin::domain::audit::ScheduleMetadata::new(
        "019a53a0-0000-7000-8000-000000000031".parse().unwrap(),
        "019a53a0-0000-7000-8000-000000000032".parse().unwrap(),
        admin::domain::scheduled_time::ScheduledTime::authorized_execution(
            fixture::now() + Duration::HOUR,
            "Europe/Berlin".into(),
        ),
    ));
    AuditEntry::try_from(input).unwrap()
}

#[expect(
    clippy::too_many_lines,
    reason = "strict authorization-before-search and read-only transaction ordering across refusals"
)]
async fn drive(scenario: &str) {
    let complete = scenario != "incomplete";
    let query_valid = !matches!(scenario, "cursor" | "limit");
    let session_present = scenario != "missing_session";
    let admin_present = scenario != "missing_admin";
    let scheduled = scenario == "schedule";
    let authorized = scenario == "valid" || scheduled;
    let events = Arc::new(Mutex::new(Vec::new()));
    let store = StoreId::new();
    let mut uow = MockUnitOfWork::new();
    let log = events.clone();
    uow.expect_begin()
        .times(usize::from(query_valid))
        .returning(move |mode| {
            assert_eq!(mode, TransactionMode::ReadOnly);
            log.lock().unwrap().push("begin");
            Ok(TxHandle::new(store, mode, ()))
        });
    let log = events.clone();
    uow.expect_commit()
        .times(usize::from(authorized))
        .returning(move |mut tx| {
            tx.take::<()>(store)?;
            log.lock().unwrap().push("commit");
            Ok(())
        });
    let log = events.clone();
    uow.expect_rollback()
        .times(usize::from(query_valid && !authorized))
        .returning(move |mut tx| {
            tx.take::<()>(store)?;
            log.lock().unwrap().push("rollback");
            Ok(())
        });
    let mut sessions = MockSessionStore::new();
    let log = events.clone();
    sessions
        .expect_lookup()
        .times(usize::from(query_valid))
        .returning(move |_, digest| {
            assert_eq!(digest, fixture::digest());
            log.lock().unwrap().push("session");
            Ok(session_present.then(|| fixture::session(complete)))
        });
    let mut admins = MockAdminRepository::new();
    let log = events.clone();
    admins
        .expect_get()
        .times(usize::from(query_valid && session_present))
        .returning(move |_, target| {
            assert_eq!(target, fixture::admin(1).id());
            log.lock().unwrap().push("admin");
            Ok(admin_present.then(|| fixture::admin(1)))
        });
    let mut audits = MockAuditRepository::new();
    let log = events.clone();
    audits
        .expect_search()
        .times(usize::from(authorized))
        .returning(move |_, query| {
            assert_eq!(
                query.filter().actor(),
                Some(Actor::Admin(fixture::admin(1).id()))
            );
            assert_eq!(
                query.filter().action(),
                Some(if scheduled {
                    AuditAction::Scheduled
                } else {
                    AuditAction::SignedIn
                })
            );
            assert_eq!(
                query.filter().subject(),
                Some(if scheduled {
                    scheduled_entry().subject()
                } else {
                    Subject::Admin(fixture::admin(1).id())
                })
            );
            assert_eq!(query.filter().from(), Some(fixture::now()));
            assert_eq!(
                query.filter().until(),
                Some(fixture::now() + Duration::MINUTE)
            );
            assert_eq!(
                query.after(),
                Some(AuditCursor {
                    occurred_at: fixture::now(),
                    id: FromStr::from_str("019a53a0-0000-7000-8000-000000000010").unwrap(),
                })
            );
            assert_eq!(query.limit(), 2);
            log.lock().unwrap().push("search");
            Ok(AuditPage {
                entries: vec![if scheduled {
                    scheduled_entry().into()
                } else {
                    entry().into()
                }],
                next: Some(AuditCursor {
                    occurred_at: entry().occurred_at(),
                    id: entry().id(),
                }),
            })
        });
    let mut clock = MockClock::new();
    clock.expect_now().returning(|| Ok(fixture::now()));
    let result = SearchAudit {
        uow: &uow,
        admins: &admins,
        sessions: &sessions,
        audits: &audits,
        clock: &clock,
    }
    .execute(SearchAuditInput {
        actor: fixture::digest(),
        filter_actor: Some(Actor::Admin(fixture::admin(1).id())),
        action: Some(if scheduled {
            AuditAction::Scheduled
        } else {
            AuditAction::SignedIn
        }),
        subject: Some(if scheduled {
            scheduled_entry().subject()
        } else {
            Subject::Admin(fixture::admin(1).id())
        }),
        from: Some(fixture::now()),
        until: Some(fixture::now() + Duration::MINUTE),
        cursor: Some(if scenario == "cursor" {
            "not-a-cursor".into()
        } else {
            format!(
                "{};019a53a0-0000-7000-8000-000000000010",
                OffsetDateTime::UNIX_EPOCH.unix_timestamp_nanos()
            )
        }),
        limit: if scenario == "limit" { 0 } else { 2 },
    })
    .await;
    assert_eq!(result.is_ok(), authorized);
    if authorized {
        let page = result.unwrap();
        assert_eq!(page.entries.len(), 1);
        assert_eq!(page.entries[0].id, entry().id());
        assert_eq!(
            page.entries[0].action,
            if scheduled {
                AuditAction::Scheduled
            } else {
                AuditAction::SignedIn
            }
        );
        if scheduled {
            let AuditMetadata::Schedule(evidence) = &page.entries[0].metadata else {
                panic!("schedule evidence missing")
            };
            assert_eq!(
                evidence.zone,
                admin::domain::audit::ZoneEvidence::Known(
                    admin::domain::audit::AuditZone::parse("Europe/Berlin".into()).unwrap()
                )
            );
        }
        assert_eq!(page.next, Some(page.entries[0].cursor.clone()));
    }
    let mut expected = Vec::new();
    if query_valid {
        expected.extend(["begin", "session"]);
        if session_present {
            expected.push("admin");
        }
        if authorized {
            expected.push("search");
        }
        expected.push(if authorized { "commit" } else { "rollback" });
    }
    assert_eq!(*events.lock().unwrap(), expected);
}
