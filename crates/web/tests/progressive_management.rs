//! T456: foundation management tasks work with plain full-page forms and no optional enhancement.
//! FR-031, FR-UX-08, AC-ADM-032.

mod support;

use std::str::FromStr;

use admin::application::seed_foundation::{SeedFoundation, SeedFoundationInput};
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use kernel::ids::{AdminId, AuditId, SessionId};
use support::{CSRF, Fixture, ORIGIN, seed_console_session};
use tower::ServiceExt;
use web::{
    console::{
        changes::changes_router, publications::publications_router, settings::settings_router,
    },
    security::{CookieSecurityPolicy, CsrfContext},
};

fn id(n: u16) -> String {
    format!("019a53a0-0000-7000-8000-{n:012x}")
}

struct Reply {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    html: String,
}

async fn send(app: &Router, request: Request<Body>) -> Reply {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let html = String::from_utf8(
        to_bytes(response.into_body(), 512 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    Reply {
        status,
        headers,
        html,
    }
}

fn get(uri: &str, token: &str, htmx: bool) -> Request<Body> {
    let mut builder = Request::get(uri).header(
        header::COOKIE,
        format!("__Host-tankhor_admin_session={token}"),
    );
    if htmx {
        builder = builder.header("hx-request", "true");
    }
    builder.body(Body::empty()).unwrap()
}

fn post(uri: &str, token: &str, body: String, htmx: bool, origin: &str) -> Request<Body> {
    let mut builder = Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::ORIGIN, origin)
        .header(
            header::COOKIE,
            format!("__Host-tankhor_admin_session={token}"),
        )
        .extension(CsrfContext::new(CSRF));
    if htmx {
        builder = builder.header("hx-request", "true");
    }
    builder.body(Body::from(body)).unwrap()
}

fn assert_full_document(reply: &Reply, label: &str) {
    assert!(
        reply
            .html
            .trim_start()
            .to_ascii_lowercase()
            .starts_with("<!doctype html>"),
        "{label}: expected a full document, got {}",
        reply.html
    );
    assert!(
        !reply.html.contains("<script>"),
        "{label}: plain flow must not need inline scripts"
    );
}

fn assert_vary_hx(reply: &Reply, label: &str) {
    let vary = reply
        .headers
        .get_all(header::VARY)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .collect::<Vec<_>>()
        .join(",")
        .to_ascii_lowercase();
    assert!(
        vary.contains("hx-request"),
        "{label}: missing Vary: HX-Request ({vary})"
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn foundation_tasks_work_without_optional_enhancements() {
    let fixture = Fixture::new();
    let author = AdminId::from_str(&id(901)).unwrap();
    let reviewer = AdminId::from_str(&id(903)).unwrap();
    let author_token =
        seed_console_session(&fixture, author, SessionId::from_str(&id(902)).unwrap()).await;
    let reviewer_token =
        seed_console_session(&fixture, reviewer, SessionId::from_str(&id(904)).unwrap()).await;
    SeedFoundation {
        uow: fixture.services.uow.as_ref(),
        settings: fixture.services.settings.as_ref(),
        flags: fixture.services.flags.as_ref(),
        audit: fixture.services.audit.as_ref(),
        clock: fixture.services.clock.as_ref(),
        ids: fixture.services.ids.as_ref(),
    }
    .execute(SeedFoundationInput {
        operation: AuditId::from_str(&id(950)).unwrap(),
        system: author,
    })
    .await
    .unwrap();

    let cookies = CookieSecurityPolicy::production();
    let settings = settings_router(fixture.services.clone(), fixture.csrf(), cookies);
    let changes = changes_router(fixture.services.clone(), fixture.csrf(), cookies);
    let publications = publications_router(fixture.services.clone(), fixture.csrf(), cookies);

    // Draft: validation preserved in a full page; HX-Request never changes the rules.
    let draft_uri = "/console/settings/upload_max_mb/drafts";
    for htmx in [false, true] {
        let invalid = send(
            &settings,
            post(
                draft_uri,
                &author_token,
                format!("value=9999&csrf_token={CSRF}&lang=en"),
                htmx,
                ORIGIN,
            ),
        )
        .await;
        assert_eq!(invalid.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_full_document(&invalid, "invalid draft");
        assert!(invalid.html.contains("value=\"9999\""));
        assert!(invalid.html.contains("aria-invalid=\"true\""));
    }
    let created = send(
        &settings,
        post(
            draft_uri,
            &author_token,
            format!("value=22&csrf_token={CSRF}&lang=en"),
            false,
            ORIGIN,
        ),
    )
    .await;
    assert_eq!(created.status, StatusCode::SEE_OTHER);
    let location = created.headers[header::LOCATION]
        .to_str()
        .unwrap()
        .to_owned();
    let change_id = location.rsplit('/').next().unwrap().to_owned();
    let (revision, baseline) = {
        let read = fixture.store.try_read_committed().unwrap();
        let draft = read.changes.values().next().unwrap();
        (
            draft.head().unwrap().to_string(),
            draft.baseline_version().to_string(),
        )
    };

    // Review page: explicit full-page forms, no htmx dependency, same page in both modes.
    let page_uri = format!("/console/changes/{change_id}?lang=en");
    let page = send(&changes, get(&page_uri, &author_token, false)).await;
    assert_eq!(page.status, StatusCode::OK);
    assert_full_document(&page, "change page");
    assert_vary_hx(&page, "change page");
    let preview_uri = format!("/console/changes/{change_id}/preview");
    assert!(
        page.html
            .contains(&format!("method=\"post\" action=\"{preview_uri}\""))
    );

    // Preview: plain POST returns the full page; HX gets the fragment; both vary on HX-Request.
    let preview_body = format!("csrf_token={CSRF}&lang=en&revision={revision}&viewport=desktop");
    let plain = send(
        &changes,
        post(
            &preview_uri,
            &author_token,
            preview_body.clone(),
            false,
            ORIGIN,
        ),
    )
    .await;
    assert_eq!(plain.status, StatusCode::OK);
    assert_full_document(&plain, "preview");
    assert_vary_hx(&plain, "preview");
    let enhanced = send(
        &changes,
        post(&preview_uri, &author_token, preview_body, true, ORIGIN),
    )
    .await;
    assert_eq!(enhanced.status, StatusCode::OK);
    assert!(
        enhanced.html.trim_start().starts_with("<main"),
        "HX preview must be the main fragment: {}",
        enhanced.html
    );
    assert!(!enhanced.html.contains("<html"));
    assert_vary_hx(&enhanced, "HX preview");

    // Recovery: stale revision is a visible 409 in both modes with the submitted revision kept.
    let stale = id(999);
    let stale_reply = send(
        &changes,
        post(
            &preview_uri,
            &author_token,
            format!("csrf_token={CSRF}&lang=en&revision={stale}&viewport=desktop"),
            false,
            ORIGIN,
        ),
    )
    .await;
    assert_eq!(stale_reply.status, StatusCode::CONFLICT);
    assert_full_document(&stale_reply, "stale preview");
    assert!(stale_reply.html.contains(&stale));
    assert!(stale_reply.html.contains("role=\"alert\""));

    // Security parity: CSRF and origin failures are identical with or without HX-Request.
    for htmx in [false, true] {
        let forbidden = send(
            &changes,
            post(
                &preview_uri,
                &author_token,
                format!("csrf_token=wrong&lang=en&revision={revision}"),
                htmx,
                ORIGIN,
            ),
        )
        .await;
        assert_eq!(forbidden.status, StatusCode::FORBIDDEN);
        let foreign = send(
            &changes,
            post(
                &preview_uri,
                &author_token,
                format!("csrf_token={CSRF}&lang=en&revision={revision}"),
                htmx,
                "https://evil.test",
            ),
        )
        .await;
        assert_eq!(foreign.status, StatusCode::FORBIDDEN);
    }

    // Approve, publish and rollback: redirects and approval rules are the same without HX.
    let preview_id = fixture
        .store
        .try_read_committed()
        .unwrap()
        .previews
        .keys()
        .next()
        .unwrap()
        .to_string();
    let approve_uri = format!("/console/changes/{change_id}/approve");
    let approved = send(
        &changes,
        post(
            &approve_uri,
            &reviewer_token,
            format!("csrf_token={CSRF}&preview_id={preview_id}"),
            false,
            ORIGIN,
        ),
    )
    .await;
    assert_eq!(approved.status, StatusCode::SEE_OTHER);
    let approval_id = fixture
        .store
        .try_read_committed()
        .unwrap()
        .approvals
        .keys()
        .next()
        .unwrap()
        .to_string();
    let publish_uri = format!("/console/changes/{change_id}/publish");
    for htmx in [false, true] {
        let without_urgent = send(
            &changes,
            post(
                &publish_uri,
                &author_token,
                format!("csrf_token={CSRF}&approval_id={approval_id}&revision_id={revision}"),
                htmx,
                ORIGIN,
            ),
        )
        .await;
        assert_eq!(without_urgent.status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert!(
        fixture
            .store
            .try_read_committed()
            .unwrap()
            .publications
            .is_empty()
    );
    let published = send(
        &changes,
        post(
            &publish_uri,
            &author_token,
            format!(
                "csrf_token={CSRF}&approval_id={approval_id}&revision_id={revision}&urgent=true"
            ),
            false,
            ORIGIN,
        ),
    )
    .await;
    assert_eq!(published.status, StatusCode::SEE_OTHER);
    assert_eq!(
        fixture
            .store
            .try_read_committed()
            .unwrap()
            .publications
            .len(),
        1
    );

    let rollback = send(
        &publications,
        post(
            &format!("/console/versions/{baseline}/rollback"),
            &author_token,
            format!("csrf_token={CSRF}&subject=setting%3Aupload_max_mb&operation=019a53a0-0000-7000-8000-000000000046"),
            false,
            ORIGIN,
        ),
    )
    .await;
    assert_eq!(rollback.status, StatusCode::SEE_OTHER);
    assert!(
        rollback.headers[header::LOCATION]
            .to_str()
            .unwrap()
            .starts_with("/console/changes/")
    );
}
