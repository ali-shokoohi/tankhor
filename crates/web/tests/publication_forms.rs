//! T402: publication forms bind exact identities and never bypass review.

mod support;

use admin::domain::{
    change_approval::Approval,
    change_preview::{EffectRule, ImpactProvenance, PopulationEvidence, PreviewReport},
    publication::{PublicationCancellationReason, PublicationRequest, PublicationState},
    scheduled_time::ScheduledTime,
};
use kernel::ids::{AdminId, ChangeId};
use support::{CSRF, Fixture, ORIGIN, seed_console_session};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tower::ServiceExt;
use web::{console::changes::changes_router, security::CookieSecurityPolicy};

fn request(method: &str, uri: &str) -> axum::http::request::Builder {
    axum::http::Request::builder().method(method).uri(uri)
}

fn session_cookie(session: &str) -> String {
    format!("tankhor_dev_admin_session={session}")
}

fn app(fixture: &Fixture) -> axum::Router {
    changes_router(
        fixture.services.clone(),
        fixture.csrf(),
        CookieSecurityPolicy::loopback_insecure_dev(),
    )
}

fn id<T: std::str::FromStr>(value: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    value.parse().unwrap()
}

fn preview(
    draft: &admin::domain::change_revision::ChangeDraft,
    now: OffsetDateTime,
    creator: AdminId,
) -> PreviewReport {
    PreviewReport::new(
        id("019a53a0-7400-7000-8000-000000000001"),
        draft,
        creator,
        ImpactProvenance::new("policy-v1", "source-v1", now).unwrap(),
        EffectRule::new("apply future requests only").unwrap(),
        vec![PopulationEvidence::known("future", 0)],
    )
    .unwrap()
}

fn approved_fixture(
    scheduled_at: Option<admin::domain::scheduled_time::ScheduledTime>,
) -> (Fixture, ChangeId, AdminId, OffsetDateTime) {
    let fixture = Fixture::new();
    let store = fixture.store.clone();
    let creator = id("019a53a0-7100-7000-8000-000000000001");
    let reviewer = id("019a53a0-7100-7000-8000-000000000002");
    store.seed(|state| {
        for admin in [creator, reviewer] {
            state.admins.insert(
                admin,
                admin::domain::admin_state::AdminState::new(
                    admin,
                    admin::domain::admin_state::Eligibility::Active,
                    admin::domain::admin_state::SecurityEpoch::new(0),
                ),
            );
        }
    });
    let now = OffsetDateTime::from_unix_timestamp(1_767_225_600).unwrap();
    let baseline = id("019a53a0-7000-7000-8000-000000000001");
    let change_id = id("019a53a0-7300-7000-8000-000000000001");
    let draft = admin::domain::change_revision::ChangeDraft::new(
        change_id,
        admin::domain::change_revision::ChangeSubject::new(
            Some(admin::domain::settings::SettingKey::UploadMaxMb),
            None,
        )
        .unwrap(),
        baseline,
        creator,
    )
    .append_revision(
        admin::domain::change_revision::ChangeRevision::new(
            id("019a53a0-7300-7000-8000-000000000002"),
            change_id,
            1,
            admin::domain::change_revision::ChangeValue::Number(30),
            scheduled_at,
            creator,
            now,
        ),
        None,
    )
    .unwrap();
    let report = preview(&draft, now, creator);
    let approval = Approval::new(
        id("019a53a0-7500-7000-8000-000000000001"),
        reviewer,
        &report,
        now,
    )
    .unwrap();
    store.seed(|state| {
        let version = admin::ports::settings_repository::SettingVersion::new(
            baseline,
            admin::domain::settings::SettingKey::UploadMaxMb,
            admin::domain::settings::SettingValue::Number(20),
            creator,
            now,
        )
        .unwrap();
        state.settings.insert(
            admin::domain::settings::SettingKey::UploadMaxMb,
            admin::ports::settings_repository::SettingRecord::new(version.clone()),
        );
        state.setting_history.insert(
            admin::domain::settings::SettingKey::UploadMaxMb,
            vec![version],
        );
        state.changes.insert(change_id, draft);
        state.previews.insert(report.id(), report);
        state.approvals.insert(approval.id(), approval);
    });
    (fixture, change_id, creator, now)
}

async fn post_form(
    fixture: &Fixture,
    change_id: ChangeId,
    session: &str,
    path: &str,
    body: String,
) -> axum::response::Response {
    app(fixture)
        .oneshot(
            request("POST", &format!("/console/changes/{change_id}/{path}"))
                .header("cookie", session_cookie(session))
                .header("origin", ORIGIN)
                .header("content-type", "application/x-www-form-urlencoded")
                .extension(web::security::CsrfContext::new(CSRF))
                .body(axum::body::Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn review_publish_forms_bind_exact_revision_and_show_zone() {
    let (fixture, change_id, creator, _now) = approved_fixture(None);
    let session = seed_console_session(
        &fixture,
        creator,
        id("019a53a0-7600-7000-8000-000000000001"),
    )
    .await;

    let response = app(&fixture)
        .oneshot(
            request("GET", &format!("/console/changes/{change_id}"))
                .header("cookie", session_cookie(&session))
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let html = String::from_utf8(
        axum::body::to_bytes(response.into_body(), 1_000_000)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    for fragment in [
        "/approve",
        "/publish",
        "/schedule-publish",
        "approval_id",
        "revision_id",
        "urgent",
        "scheduled_local",
        "zone",
        "Asia/Tehran",
    ] {
        assert!(html.contains(fragment), "missing {fragment} in {html}");
    }

    let response = post_form(
        &fixture,
        change_id,
        &session,
        "publish",
        format!(
            "csrf_token={CSRF}&approval_id=019a53a0-7500-7000-8000-000000000099&revision_id={}&urgent=true",
            "019a53a0-7300-7000-8000-000000000099"
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        axum::http::StatusCode::UNPROCESSABLE_ENTITY
    );

    let read = fixture.store.try_read_committed().unwrap();
    assert!(read.publications.is_empty());
    assert!(
        read.audit_entries
            .values()
            .all(|entry| entry.action() != admin::domain::audit::AuditAction::Published)
    );
}

#[tokio::test]
async fn publish_requires_review_and_explicit_urgent_confirmation() {
    let (fixture, change_id, creator, _now) = approved_fixture(None);
    let session = seed_console_session(
        &fixture,
        creator,
        id("019a53a0-7600-7000-8000-000000000011"),
    )
    .await;
    let response = post_form(
        &fixture,
        change_id,
        &session,
        "publish",
        format!(
            "csrf_token={CSRF}&approval_id=019a53a0-7500-7000-8000-000000000001&revision_id=019a53a0-7300-7000-8000-000000000002"
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        axum::http::StatusCode::UNPROCESSABLE_ENTITY
    );
    assert!(
        fixture
            .store
            .try_read_committed()
            .unwrap()
            .publications
            .is_empty()
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn cancelled_publication_shows_reason_and_different_admin_reschedules_with_new_identity() {
    let schedule = ScheduledTime::authorized_execution(
        datetime_2026_january_second(),
        "Asia/Tehran".to_owned(),
    );
    let (fixture, change_id, creator, now) = approved_fixture(Some(schedule.clone()));
    let reviewer = id("019a53a0-7100-7000-8000-000000000002");
    let original_id = id("019a53a0-7700-7000-8000-000000000001");
    let (mut original, baseline) = {
        let read = fixture.store.try_read_committed().unwrap();
        let draft = read.changes.get(&change_id).unwrap();
        let report = read.previews.values().next().unwrap();
        let approval = read.approvals.values().next().unwrap();
        let scheduler = read.admins.get(&creator).unwrap();
        (
            PublicationRequest::new_scheduled(
                original_id,
                scheduler,
                draft,
                approval,
                report,
                draft.baseline_version(),
                &schedule,
                None,
            )
            .unwrap(),
            draft.baseline_version(),
        )
    };
    original
        .mark_cancelled(
            PublicationCancellationReason::SchedulingAdminEpochChanged,
            now + time::Duration::hours(2),
        )
        .unwrap();
    fixture.store.seed(|state| {
        state.publications.insert(original_id, original.clone());
    });
    let creator_session = seed_console_session(
        &fixture,
        creator,
        id("019a53a0-7600-7000-8000-000000000012"),
    )
    .await;
    let response = app(&fixture)
        .oneshot(
            request(
                "GET",
                &format!("/console/changes/{change_id}?publication={original_id}&lang=fa"),
            )
            .header("cookie", session_cookie(&creator_session))
            .body(axum::body::Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();
    let html = String::from_utf8(
        axum::body::to_bytes(response.into_body(), 1_000_000)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    for fragment in [
        "data-publication-state=\"cancelled\"",
        "scheduling-admin-epoch-changed",
        "reschedules_publication_id",
        &original_id.to_string(),
        &baseline.to_string(),
    ] {
        assert!(html.contains(fragment), "missing {fragment} in {html}");
    }

    let replacement_schedule = ScheduledTime::authorized_execution(
        datetime_2026_january_second() + time::Duration::days(1),
        "Asia/Tehran".to_owned(),
    );
    let replacement_preview_id = id("019a53a0-7400-7000-8000-000000000002");
    let replacement_approval_id = id("019a53a0-7500-7000-8000-000000000002");
    fixture.store.seed(|state| {
        let draft = state.changes.get(&change_id).unwrap().clone();
        let revision = admin::domain::change_revision::ChangeRevision::new(
            id("019a53a0-7300-7000-8000-000000000003"),
            change_id,
            2,
            admin::domain::change_revision::ChangeValue::Number(30),
            Some(replacement_schedule.clone()),
            creator,
            now,
        );
        let expected_head = draft.head();
        let draft = draft.append_revision(revision, expected_head).unwrap();
        let report = PreviewReport::new(
            replacement_preview_id,
            &draft,
            creator,
            ImpactProvenance::new("policy-v1", "source-v1", now).unwrap(),
            EffectRule::new("apply future requests only").unwrap(),
            vec![PopulationEvidence::known("future", 0)],
        )
        .unwrap();
        let approval = Approval::new(replacement_approval_id, reviewer, &report, now).unwrap();
        state.changes.insert(change_id, draft);
        state.previews.insert(report.id(), report);
        state.approvals.insert(approval.id(), approval);
    });
    let reviewer_session = seed_console_session(
        &fixture,
        reviewer,
        id("019a53a0-7600-7000-8000-000000000013"),
    )
    .await;
    let response = post_form(
        &fixture,
        change_id,
        &reviewer_session,
        "schedule-publish",
        format!(
            "csrf_token={CSRF}&approval_id={replacement_approval_id}&revision_id=019a53a0-7300-7000-8000-000000000003&scheduled_local=2026-01-03T03%3A30&zone=Asia%2FTehran&reschedules_publication_id={original_id}"
        ),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::SEE_OTHER);
    let read = fixture.store.try_read_committed().unwrap();
    assert_eq!(read.publications.len(), 2);
    assert_eq!(
        read.publications.get(&original_id).unwrap().state(),
        PublicationState::Cancelled
    );
    let replacement = read
        .publications
        .values()
        .find(|request| request.id() != original_id)
        .unwrap();
    assert_eq!(replacement.reschedules_publication_id(), Some(original_id));
    assert_eq!(replacement.state(), PublicationState::Pending);
}

fn datetime_2026_january_second() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_767_312_000).unwrap()
}

#[tokio::test]
async fn scheduling_accepts_future_offset_and_rejects_dst_gap_and_overlap() {
    let scheduled = admin::domain::scheduled_time::ScheduledTime::from_console(
        "2026-01-02T03:30",
        Some("Asia/Tehran"),
        OffsetDateTime::UNIX_EPOCH,
    )
    .unwrap();
    let (fixture, change_id, creator, _now) = approved_fixture(Some(scheduled));
    let session = seed_console_session(
        &fixture,
        creator,
        id("019a53a0-7600-7000-8000-000000000002"),
    )
    .await;
    let revision = fixture.store.try_read_committed().unwrap().changes[&change_id]
        .head()
        .unwrap()
        .to_string();
    let response = post_form(
        &fixture,
        change_id,
        &session,
        "schedule-publish",
        format!("csrf_token={CSRF}&approval_id=019a53a0-7500-7000-8000-000000000001&revision_id={revision}&scheduled_local=2026-01-02T03%3A30&zone=Asia%2FTehran"),
    )
    .await;
    assert_eq!(response.status(), axum::http::StatusCode::SEE_OTHER);
    let scheduled = fixture
        .store
        .try_read_committed()
        .unwrap()
        .publications
        .values()
        .next()
        .unwrap()
        .clone();
    assert_eq!(
        scheduled.scheduled_at().format(&Rfc3339).unwrap(),
        "2026-01-02T00:00:00Z"
    );
    assert_eq!(scheduled.state(), PublicationState::Pending);

    for local in ["2026-03-29T02:30", "2026-10-25T02:30"] {
        let response = post_form(
            &fixture,
            change_id,
            &session,
            "schedule-publish",
            format!("csrf_token={CSRF}&approval_id=019a53a0-7500-7000-8000-000000000001&revision_id={revision}&scheduled_local={local}&zone=Europe%2FBerlin"),
        )
        .await;
        assert_eq!(
            response.status(),
            axum::http::StatusCode::UNPROCESSABLE_ENTITY
        );
    }
}
