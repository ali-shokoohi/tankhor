mod support;

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use support::{CSRF, Fixture, factor_fixture};
use tower::ServiceExt;
use web::{
    console::{auth::second_factor_router, enrollment::enrollment_router},
    security::{CookieKind, CookieSecurityPolicy},
};

#[tokio::test]
async fn sign_in_factor_page_delegates_before_rendering() {
    use admin::{
        domain::auth_state::AuthPurpose,
        ports::{
            admin_authenticator::{AdminAuthenticator, TokenPurpose},
            session_store::MockSessionStore,
        },
    };
    use kernel::error::{DomainError, ErrorCode};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let mut fixture = Fixture::new();
    let cookies = CookieSecurityPolicy::production();
    let crypto = &fixture.authenticator;
    let proof = crypto
        .issue_token(TokenPurpose::PrimaryProof)
        .await
        .unwrap();
    let browser = crypto.issue_token(TokenPurpose::Browser).await.unwrap();
    let cookie = format!(
        "{}={}; {}={}",
        CookieKind::PrimaryProof.cookie_name(cookies),
        std::str::from_utf8(proof.expose()).unwrap(),
        CookieKind::PrimaryCeremony.cookie_name(cookies),
        std::str::from_utf8(browser.expose()).unwrap()
    );
    let reference = crypto
        .token_digest(TokenPurpose::PrimaryProof, proof)
        .await
        .unwrap();
    let bound_browser = crypto
        .token_digest(TokenPurpose::Browser, browser)
        .await
        .unwrap();
    // Exercise the service through its existing authoritative decision boundary.
    // Neither of the opaque test inputs refers to a stored proof or credential.
    let calls = Arc::new(AtomicUsize::new(0));
    let record = calls.clone();
    let mut decisions = MockSessionStore::new();
    decisions
        .expect_primary_binding()
        .returning(move |_, r, b, purpose, _| {
            assert_eq!(
                (r, b, purpose),
                (
                    reference.clone(),
                    bound_browser.clone(),
                    AuthPurpose::SignIn
                )
            );
            record.fetch_add(1, Ordering::SeqCst);
            Err(DomainError::unauthorised(ErrorCode::AuthenticationRequired))
        });
    fixture.services.sessions = Arc::new(decisions);
    let response = second_factor_router(fixture.services.clone(), fixture.csrf(), cookies)
        .oneshot(Request::get("/console/sign-in/second-factor?lang=en&target=019a53a0-0000-7000-8000-000000000001&session=019a53a0-0000-7000-8000-000000000002&epoch=0")
            .header(header::COOKIE, cookie).extension(web::security::CsrfContext::new(CSRF))
            .body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "expected one authoritative SignIn decision"
    );
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert!(!response.headers().contains_key(header::SET_COOKIE));
    let body = String::from_utf8(
        to_bytes(response.into_body(), 65536)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    for private in [
        "/console/sign-in/totp",
        "/console/sign-in/passkey",
        "credential_revision",
    ] {
        assert!(!body.contains(private));
    }
    assert!(
        fixture
            .store
            .try_read_committed()
            .unwrap()
            .admin_sessions
            .is_empty()
    );
}

#[tokio::test]
async fn no_js_totp_and_no_htmx_access_have_equivalent_security() {
    let fixture = Fixture::new();
    let primary = factor_fixture::sign_in(&fixture).await;
    let cookies = CookieSecurityPolicy::production();
    let cookie = format!(
        "{}={}; {}={}",
        CookieKind::PrimaryProof.cookie_name(cookies),
        primary.proof,
        CookieKind::PrimaryCeremony.cookie_name(cookies),
        primary.browser,
    );
    let second = second_factor_router(fixture.services.clone(), fixture.csrf(), cookies)
        .oneshot(
            Request::get("/console/sign-in/second-factor?lang=en")
                .header(header::COOKIE, &cookie)
                .extension(web::security::CsrfContext::new(CSRF))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::OK);
    assert_eq!(second.headers()[header::CACHE_CONTROL], "no-store");
    let html = String::from_utf8(
        to_bytes(second.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(html.contains("action=\"/console/sign-in/totp\""));
    assert!(html.contains("name=\"code\""));
    assert!(html.contains("noscript"));
    assert!(html.contains("role=\"note\""));
    assert!(!html.contains("htmx"));
    assert!(!html.contains("data-auto-enrol"));
    assert!(html.contains("type=\"hidden\" name=\"credential_revision\" value=\"1\""));
}

#[tokio::test]
async fn enrollment_proof_is_preserved_only_for_enrollment() {
    let fixture = Fixture::new();
    let enrollment = factor_fixture::enrollment(&fixture).await;
    let cookies = CookieSecurityPolicy::production();
    let cookie = format!(
        "{}={}; {}={}",
        CookieKind::PrimaryProof.cookie_name(cookies),
        enrollment.proof,
        CookieKind::PrimaryCeremony.cookie_name(cookies),
        enrollment.browser
    );
    let before = fixture.store.try_read_committed().unwrap();
    let denied = second_factor_router(fixture.services.clone(), fixture.csrf(), cookies)
        .oneshot(
            Request::get("/console/sign-in/second-factor?lang=en")
                .header(header::COOKIE, &cookie)
                .extension(web::security::CsrfContext::new(CSRF))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(denied.headers()[header::CACHE_CONTROL], "no-store");
    assert!(!denied.headers().contains_key(header::SET_COOKIE));
    let body =
        String::from_utf8(to_bytes(denied.into_body(), 65536).await.unwrap().to_vec()).unwrap();
    assert!(
        !body.contains("/console/sign-in/totp")
            && !body.contains("credential_revision")
            && !body.contains("/console/sign-in/passkey")
    );
    let after = fixture.store.try_read_committed().unwrap();
    assert_eq!(before.admin_pending, after.admin_pending);
    assert_eq!(before.admins, after.admins);
    assert_eq!(before.audit_entries, after.audit_entries);
    assert!(after.admin_sessions.is_empty());
    let enrollment_page = enrollment_router(fixture.services.clone(), cookies)
        .oneshot(
            Request::get(format!(
                "/console/access/enrol?target={}&session={}&epoch=0&purpose=addition&lang=en",
                enrollment.check.binding.target, enrollment.check.binding.session
            ))
            .header(header::COOKIE, cookie)
            .extension(web::security::CsrfContext::new(CSRF))
            .body(Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(enrollment_page.status(), StatusCode::OK);
    let html = String::from_utf8(
        to_bytes(enrollment_page.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(html.contains("action=\"/console/enrol/totp/begin\""));
    assert!(html.contains("action=\"/console/enrol/passkey/begin\""));
    assert!(html.contains("noscript"));
    assert!(html.contains("role=\"note\""));
    assert!(!html.contains("hx-"));
}
