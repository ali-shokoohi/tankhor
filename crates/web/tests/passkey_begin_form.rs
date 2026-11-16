mod support;

use admin::domain::auth_state::{AuthStage, BindingDigest};
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use support::{CSRF, Fixture, ORIGIN, seed_primary};
use tower::ServiceExt;
use web::{
    console::auth::{OriginBinding, passkey_begin_router},
    security::{CookieKind, CookieSecurityPolicy, CsrfContext},
};

#[tokio::test]
async fn passkey_begin_form_escapes_public_options_and_never_exposes_server_state() {
    let fixture = Fixture::new();
    let (proof, browser, credential) = seed_primary(&fixture).await;
    let cookies = CookieSecurityPolicy::production();
    let app = passkey_begin_router(fixture.services.clone(), fixture.csrf(), cookies);
    let response = app
        .oneshot(
            Request::post("/console/sign-in/passkey/begin")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .header(header::ORIGIN, ORIGIN)
                .header(
                    header::COOKIE,
                    format!(
                        "{}={proof}; {}={browser}",
                        CookieKind::PrimaryProof.cookie_name(cookies),
                        CookieKind::PrimaryCeremony.cookie_name(cookies)
                    ),
                )
                .extension(OriginBinding(BindingDigest::new([8; 32])))
                .extension(CsrfContext::new(CSRF))
                .body(Body::from(format!(
                    "credential={credential}&target=019a53a0-0000-7000-8000-000000000001&session=019a53a0-0000-7000-8000-000000000003&epoch=0&csrf_token={CSRF}&lang=en"
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert!(response.headers().contains_key(header::SET_COOKIE));
    let body = String::from_utf8(
        to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(body.contains("public-options"));
    assert!(!body.contains("server-state"));
    assert!(!body.contains("protected_state"));
    assert!(!body.contains("<script>"));
    let state = fixture.store.try_read_committed().unwrap();
    assert!(state.admin_sessions.is_empty());
    assert!(
        state
            .admin_pending
            .values()
            .any(|pending| pending.state().binding().stage == AuthStage::Passkey)
    );
}
