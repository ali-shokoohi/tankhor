mod support;

#[tokio::test]
async fn admin_list_offers_target_bound_recovery_for_another_admin() {
    let fixture = Fixture::new();
    let actor = "019a53a0-0000-7000-8000-000000000021".parse().unwrap();
    let victim = "019a53a0-0000-7000-8000-000000000024".parse().unwrap();
    let token = seed_console_session(
        &fixture,
        actor,
        "019a53a0-0000-7000-8000-000000000022".parse().unwrap(),
    )
    .await;
    seed_console_session(
        &fixture,
        victim,
        "019a53a0-0000-7000-8000-000000000025".parse().unwrap(),
    )
    .await;
    let response = admin_list_router(fixture.services.clone(), CookieSecurityPolicy::production())
        .oneshot(
            Request::get("/console/admins?lang=en")
                .extension(web::security::CsrfContext::new(support::CSRF))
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
    let html = String::from_utf8(
        to_bytes(response.into_body(), 65536)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(html.contains(&victim.to_string()));
    let forms = html
        .split("<form ")
        .skip(1)
        .filter_map(|s| s.split_once("</form>").map(|(f, _)| f));
    let bound = forms
        .filter(|f| {
            f.contains("method=\"post\"")
                && f.contains("/recover\"")
                && f.contains(&victim.to_string())
                && f.contains("name=\"csrf_token\"")
                && f.contains(support::CSRF)
        })
        .count();
    assert_eq!(
        bound, 1,
        "expected one target-bound recovery form for the other administrator"
    );
}

use std::str::FromStr;

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use kernel::ids::{AdminId, SessionId};
use support::{Fixture, seed_console_session};
use tower::ServiceExt;
use web::{console::admins::admin_list_router, security::CookieSecurityPolicy};

#[tokio::test]
async fn admin_list_page_has_required_authorization_and_bound_state() {
    let fixture = Fixture::new();
    let admin = AdminId::from_str("019a53a0-0000-7000-8000-000000000021").unwrap();
    let session = SessionId::from_str("019a53a0-0000-7000-8000-000000000022").unwrap();
    let token = seed_console_session(&fixture, admin, session).await;
    let cookies = CookieSecurityPolicy::production();
    let response = admin_list_router(fixture.services.clone(), cookies)
        .oneshot(
            Request::get("/console/admins?lang=en&limit=50")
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
    let html = String::from_utf8(
        to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(html.contains(&admin.to_string()));
    assert!(html.contains("lang=\"en\""));
    assert!(html.contains("dir=\"ltr\""));
    assert!(!html.contains("synthetic"));

    let denied = admin_list_router(fixture.services.clone(), cookies)
        .oneshot(Request::get("/console/admins").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(denied.headers()[header::CACHE_CONTROL], "no-store");
}
