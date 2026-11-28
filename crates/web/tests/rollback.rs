//! T404: publication/version detail and reviewed rollback preserve history.

mod support;

use admin::domain::{
    admin_state::{AdminState, Eligibility, SecurityEpoch},
    change_approval::Approval,
    change_preview::{EffectRule, ImpactProvenance, PopulationEvidence, PreviewReport},
    change_revision::{ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue},
    publication::{PublicationCancellationReason, PublicationRequest, PublicationState},
    scheduled_time::ScheduledTime,
    settings::{SettingKey, SettingValue},
};
use admin::ports::settings_repository::{SettingRecord, SettingVersion};
use kernel::ids::{AdminId, ChangeId, VersionId};
use support::{CSRF, Fixture, ORIGIN, seed_console_session};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tower::ServiceExt;
use web::{console::publications::publications_router, security::CookieSecurityPolicy};

fn id<T: std::str::FromStr>(value: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    value.parse().unwrap()
}

fn cookie(session: &str) -> String {
    format!("tankhor_dev_admin_session={session}")
}

fn app(fixture: &Fixture) -> axum::Router {
    publications_router(
        fixture.services.clone(),
        fixture.csrf(),
        CookieSecurityPolicy::loopback_insecure_dev(),
    )
}

#[tokio::test]
#[allow(clippy::similar_names, clippy::too_many_lines)]
async fn rollback_and_publication_detail_keep_history_attributed() {
    let fixture = Fixture::new();
    let scheduler = id::<AdminId>("019a53a0-8100-7000-8000-000000000001");
    let approver = id::<AdminId>("019a53a0-8100-7000-8000-000000000002");
    let now = OffsetDateTime::from_unix_timestamp(1_767_225_600).unwrap();
    let baseline = id::<VersionId>("019a53a0-8200-7000-8000-000000000001");
    let published = id::<VersionId>("019a53a0-8200-7000-8000-000000000002");
    let change = id::<ChangeId>("019a53a0-8250-7000-8000-000000000001");
    let scheduled = ScheduledTime::authorized_execution(now, "Asia/Tehran".to_owned());
    let draft = ChangeDraft::new(
        change,
        ChangeSubject::Setting(SettingKey::UploadMaxMb),
        baseline,
        scheduler,
    )
    .append_revision(
        ChangeRevision::new(
            id("019a53a0-8250-7000-8000-000000000002"),
            change,
            1,
            ChangeValue::Number(25),
            Some(scheduled.clone()),
            scheduler,
            now,
        ),
        None,
    )
    .unwrap();
    let report = PreviewReport::new(
        id("019a53a0-8400-7000-8000-000000000001"),
        &draft,
        scheduler,
        ImpactProvenance::new("policy-v1", "source-v1", now).unwrap(),
        EffectRule::new("new requests only").unwrap(),
        vec![PopulationEvidence::known("future", 0)],
    )
    .unwrap();
    let approval = Approval::new(
        id("019a53a0-8500-7000-8000-000000000001"),
        approver,
        &report,
        now,
    )
    .unwrap();
    let scheduler_state = AdminState::new(scheduler, Eligibility::Active, SecurityEpoch::new(0));
    let completed_id = id("019a53a0-8600-7000-8000-000000000001");
    let mut completed = PublicationRequest::new_scheduled(
        completed_id,
        &scheduler_state,
        &draft,
        &approval,
        &report,
        baseline,
        &scheduled,
        None,
    )
    .unwrap();
    let actual = now + time::Duration::minutes(75);
    completed.mark_completed(published, actual).unwrap();
    let cancelled_id = id("019a53a0-8600-7000-8000-000000000002");
    let mut cancelled = PublicationRequest::new_scheduled(
        cancelled_id,
        &scheduler_state,
        &draft,
        &approval,
        &report,
        baseline,
        &scheduled,
        None,
    )
    .unwrap();
    cancelled
        .mark_cancelled(
            PublicationCancellationReason::SchedulingAdminEpochChanged,
            actual,
        )
        .unwrap();

    fixture.store.seed(|state| {
        state.admins.insert(scheduler, scheduler_state.clone());
        state.admins.insert(
            approver,
            AdminState::new(approver, Eligibility::Active, SecurityEpoch::new(0)),
        );
        let old = SettingVersion::new(
            baseline,
            SettingKey::UploadMaxMb,
            SettingValue::Number(20),
            scheduler,
            now,
        )
        .unwrap();
        let current = SettingVersion::new(
            published,
            SettingKey::UploadMaxMb,
            SettingValue::Number(25),
            scheduler,
            actual,
        )
        .unwrap();
        state
            .settings
            .insert(SettingKey::UploadMaxMb, SettingRecord::new(current.clone()));
        state
            .setting_history
            .insert(SettingKey::UploadMaxMb, vec![old, current]);
        state.publications.insert(completed_id, completed);
        state.publications.insert(cancelled_id, cancelled);
    });
    let session = seed_console_session(
        &fixture,
        scheduler,
        id("019a53a0-8700-7000-8000-000000000001"),
    )
    .await;

    for (publication, state, reason) in [
        (completed_id, "completed", ""),
        (cancelled_id, "cancelled", "scheduling-admin-epoch-changed"),
    ] {
        let response = app(&fixture)
            .oneshot(
                axum::http::Request::builder()
                    .method("GET")
                    .uri(format!("/console/publications/{publication}?lang=fa"))
                    .header("cookie", cookie(&session))
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let html = String::from_utf8(
            axum::body::to_bytes(response.into_body(), 1_000_000)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        for fragment in [
            state,
            &scheduler.to_string(),
            &approver.to_string(),
            "system_worker",
            &scheduled.utc().format(&Rfc3339).unwrap(),
            &actual.format(&Rfc3339).unwrap(),
            reason,
        ] {
            assert!(html.contains(fragment), "missing {fragment} in {html}");
        }
        if state == "cancelled" {
            assert!(html.contains("reschedules_publication_id"));
            assert!(!html.contains("data-publication-state=\"completed\""));
        }
    }

    let response = app(&fixture)
        .oneshot(
            axum::http::Request::builder()
                .method("GET")
                .uri(format!(
                    "/console/versions/{baseline}?subject=setting%3Aupload_max_mb&lang=en"
                ))
                .header("cookie", cookie(&session))
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let html = String::from_utf8(
        axum::body::to_bytes(response.into_body(), 1_000_000)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(html.contains(&format!("/console/versions/{baseline}/rollback")));
    assert!(html.contains("setting:upload_max_mb"));
    assert!(html.contains("rollback"));

    let response = app(&fixture)
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri(format!("/console/versions/{baseline}/rollback"))
                .header("cookie", cookie(&session))
                .header("origin", ORIGIN)
                .header("content-type", "application/x-www-form-urlencoded")
                .extension(web::security::CsrfContext::new(CSRF))
                .body(axum::body::Body::from(format!(
                    "csrf_token={CSRF}&subject=setting%3Aupload_max_mb&operation=019a53a0-0000-7000-8000-000000000046"
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::SEE_OTHER);
    let location = response
        .headers()
        .get("location")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(location.starts_with("/console/changes/"));

    let read = fixture.store.try_read_committed().unwrap();
    assert_eq!(read.changes.len(), 1);
    let rollback = read.changes.values().next().unwrap();
    assert_eq!(rollback.current().unwrap().value(), ChangeValue::Number(20));
    assert_eq!(rollback.creator(), scheduler);
    assert_eq!(
        read.setting_history
            .get(&SettingKey::UploadMaxMb)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        read.settings
            .get(&SettingKey::UploadMaxMb)
            .unwrap()
            .version()
            .version(),
        published
    );
    assert_eq!(
        read.publications.get(&completed_id).unwrap().state(),
        PublicationState::Completed
    );
    assert_eq!(
        read.publications.get(&cancelled_id).unwrap().state(),
        PublicationState::Cancelled
    );
}
