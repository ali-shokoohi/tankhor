mod support;

use std::str::FromStr;

use admin::domain::audit::{
    Actor, AuditAction, AuditEntry, AuditInput, AuditMetadata, Factor, ReasonCode, Subject,
};
use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use kernel::ids::{AdminId, SessionId};
use support::{Fixture, seed_console_session};
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;
use web::{console::audit::audit_router, security::CookieSecurityPolicy};

fn admin() -> AdminId {
    AdminId::from_str("019a53a0-0000-7000-8000-000000000021").unwrap()
}

fn entry(n: u8, action: AuditAction) -> AuditEntry {
    AuditEntry::try_from(AuditInput {
        id: format!("019a53a0-0000-7000-8000-{n:012}").parse().unwrap(),
        event_key: format!("019a53a0-0001-7000-8000-{n:012}").parse().unwrap(),
        actor: Some(if action == AuditAction::RestoreEnrollmentGranted {
            Actor::RecoveryCoordinator(
                kernel::ids::CoordinatorId::try_new(admin().as_uuid()).unwrap(),
            )
        } else {
            Actor::Admin(admin())
        }),
        action: Some(action),
        subject: Some(Subject::Admin(admin())),
        occurred_at: Some(OffsetDateTime::UNIX_EPOCH + Duration::seconds(i64::from(n - 1))),
        reason: Some(
            if matches!(
                action,
                AuditAction::RestoreEnrollmentGranted | AuditAction::MaintenanceEnrollmentCompleted
            ) {
                ReasonCode::AdminRecovery
            } else {
                ReasonCode::Authentication
            },
        ),
        metadata: if matches!(
            action,
            AuditAction::SignedIn | AuditAction::MaintenanceEnrollmentCompleted
        ) {
            AuditMetadata::Factor(Factor::Totp)
        } else {
            AuditMetadata::None
        },
    })
    .unwrap()
}

async fn body(response: axum::response::Response) -> String {
    String::from_utf8(
        to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap()
}

#[tokio::test]
async fn restore_grant_is_searchable_by_typed_actor_and_action() {
    let fixture = Fixture::new();
    let token = seed_console_session(
        &fixture,
        admin(),
        "019a53a0-0000-7000-8000-000000000022".parse().unwrap(),
    )
    .await;
    let grant = entry(2, AuditAction::RestoreEnrollmentGranted);
    let completion = entry(3, AuditAction::MaintenanceEnrollmentCompleted);
    fixture.store.seed(|state| {
        state.audit_entries.insert(grant.id(), grant.clone());
        state
            .audit_entries
            .insert(completion.id(), completion.clone());
    });
    let actor = format!("recovery_coordinator:{}", admin());
    let response = audit_router(fixture.services.clone(), CookieSecurityPolicy::production())
        .oneshot(
            Request::get(format!(
                "/console/audit?actor={actor}&action=restore_enrollment_granted"
            ))
            .header(
                header::COOKIE,
                format!("__Host-tankhor_admin_session={token}"),
            )
            .body(Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let html = body(response).await;
    assert!(html.contains(&grant.id().to_string()));
    assert!(html.contains(&format!(">{actor}</code>")));
    assert!(html.contains(">restore_enrollment_granted</code>"));
    let response = audit_router(fixture.services.clone(), CookieSecurityPolicy::production())
        .oneshot(
            Request::get("/console/audit?action=maintenance_enrollment_completed")
                .header(
                    header::COOKIE,
                    format!("__Host-tankhor_admin_session={token}"),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let html = body(response).await;
    assert!(html.contains(&completion.id().to_string()));
    assert!(html.contains(">maintenance_enrollment_completed</code>"));
    assert!(!html.contains(&grant.id().to_string()));
}

#[tokio::test]
async fn historical_schedule_unavailable_zone_is_localized_and_attributable() {
    use admin::domain::audit::{AuditReadEntry, ScheduleEvidence, ZoneEvidence};
    for (lang, text) in [
        ("en", "The original time zone is unavailable."),
        ("fa", "منطقهٔ زمانی اصلی در دسترس نیست."),
    ] {
        let fixture = Fixture::new();
        let token = seed_console_session(
            &fixture,
            admin(),
            "019a53a0-0000-7000-8000-000000000022".parse().unwrap(),
        )
        .await;
        let original = entry(1, AuditAction::SignedIn);
        let row = AuditReadEntry::historical_schedule(
            &AuditInput {
                id: original.id(),
                event_key: original.event_key(),
                actor: Some(original.actor()),
                action: Some(AuditAction::Scheduled),
                subject: Some(Subject::Change(
                    "019a53a0-0000-7000-8000-000000000030".parse().unwrap(),
                )),
                occurred_at: Some(original.occurred_at()),
                reason: Some(ReasonCode::ChangeScheduled),
                metadata: AuditMetadata::None,
            },
            ScheduleEvidence {
                revision_id: "019a53a0-0000-7000-8000-000000000031".parse().unwrap(),
                approval_id: "019a53a0-0000-7000-8000-000000000032".parse().unwrap(),
                scheduled_at: OffsetDateTime::UNIX_EPOCH + Duration::HOUR,
                zone: ZoneEvidence::Unavailable,
            },
        )
        .unwrap();
        fixture.store.seed(|state| {
            state.historical_audit_entries.insert(row.id(), row.clone());
        });
        let response = audit_router(fixture.services.clone(), CookieSecurityPolicy::production())
            .oneshot(
                Request::get(format!("/console/audit?lang={lang}"))
                    .header(
                        header::COOKIE,
                        format!("__Host-tankhor_admin_session={token}"),
                    )
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let html = body(response).await;
        assert!(
            html.contains(text),
            "missing localized historical evidence status"
        );
        assert!(html.contains(&row.id().to_string()));
        assert!(html.contains(&admin().to_string()));
        assert!(!html.contains("Asia/Tehran"));
        assert_eq!(
            fixture
                .store
                .try_read_committed()
                .unwrap()
                .historical_audit_entries
                .get(&row.id()),
            Some(&row)
        );
    }
}

#[tokio::test]
async fn audit_entries_cannot_be_edited_or_deleted() {
    let fixture = Fixture::new();
    let token = seed_console_session(
        &fixture,
        admin(),
        SessionId::from_str("019a53a0-0000-7000-8000-000000000022").unwrap(),
    )
    .await;
    let original = entry(1, AuditAction::SignedIn);
    fixture.store.seed(|state| {
        state.audit_entries.insert(original.id(), original.clone());
    });
    let before = fixture.store.try_read_committed().unwrap().audit_entries;

    for (method, uri) in [
        (Method::PATCH, format!("/console/audit/{}", original.id())),
        (Method::DELETE, format!("/console/audit/{}", original.id())),
        (
            Method::POST,
            format!("/console/audit/{}/delete", original.id()),
        ),
    ] {
        let response = audit_router(fixture.services.clone(), CookieSecurityPolicy::production())
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .header(
                        header::COOKIE,
                        format!("__Host-tankhor_admin_session={token}"),
                    )
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(matches!(
            response.status(),
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED
        ));
    }
    assert_eq!(
        fixture.store.try_read_committed().unwrap().audit_entries,
        before
    );
}

#[tokio::test]
async fn audit_search_requires_current_admin() {
    let fixture = Fixture::new();
    let token = seed_console_session(
        &fixture,
        admin(),
        SessionId::from_str("019a53a0-0000-7000-8000-000000000022").unwrap(),
    )
    .await;
    fixture.store.seed(|state| {
        for (n, action) in [
            (1, AuditAction::SignedIn),
            (2, AuditAction::SignedIn),
            (3, AuditAction::OtpRequested),
        ] {
            let entry = entry(n, action);
            state.audit_entries.insert(entry.id(), entry);
        }
    });
    let cookies = CookieSecurityPolicy::production();
    let denied = audit_router(fixture.services.clone(), cookies)
        .oneshot(Request::get("/console/audit").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(denied.headers()[header::CACHE_CONTROL], "no-store");

    let query = format!(
        "/console/audit?lang=en&actor=admin:{}&action=signed_in&subject=admin:{}&from=1970-01-01T00:00:00Z&until=1970-01-01T00:00:03Z&limit=1",
        admin(),
        admin()
    );
    let first = audit_router(fixture.services.clone(), cookies)
        .oneshot(
            Request::get(&query)
                .header(
                    header::COOKIE,
                    format!("__Host-tankhor_admin_session={token}"),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(first.headers()[header::CACHE_CONTROL], "no-store");
    let html = body(first).await;
    for filter in ["actor", "action", "subject", "from", "until"] {
        assert!(
            html.contains(&format!("name=\"{filter}\"")),
            "missing {filter} filter"
        );
    }
    assert!(html.contains("name=\"limit\""));
    assert!(html.contains("lang=\"en\""));
    assert!(html.contains("dir=\"ltr\""));
    assert!(html.contains(&entry(1, AuditAction::SignedIn).id().to_string()));
    assert!(!html.contains(&entry(2, AuditAction::SignedIn).id().to_string()));
    assert!(!html.contains(&entry(3, AuditAction::OtpRequested).id().to_string()));
    assert!(html.contains("cursor="));
    assert!(!html.contains("synthetic-phone-or-secret"));

    let cursor = admin::domain::audit_query::KeysetCursor::new(
        OffsetDateTime::UNIX_EPOCH,
        entry(1, AuditAction::SignedIn).id(),
    );
    let second = audit_router(fixture.services.clone(), cookies)
        .oneshot(
            Request::get(format!("{query}&cursor={cursor}"))
                .header(
                    header::COOKIE,
                    format!("__Host-tankhor_admin_session={token}"),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::OK);
    let html = body(second).await;
    assert!(html.contains(&entry(2, AuditAction::SignedIn).id().to_string()));
    assert!(!html.contains(&entry(1, AuditAction::SignedIn).id().to_string()));
    assert!(!html.contains(&entry(3, AuditAction::OtpRequested).id().to_string()));
}
