//! T469: HTTP authentication uses issued browser state, never injected extensions.
mod support;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use tower::ServiceExt;
use web::security::CookieSecurityPolicy;

fn loopback_request(path: &str) -> axum::http::request::Builder {
    Request::builder()
        .uri(path)
        .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            5555,
        ))))
}

async fn authorized_target(
    f: &support::Fixture,
    purpose: admin::domain::admin_state::EnrollmentPurpose,
) -> (&'static str, admin::domain::admin_state::SecurityEpoch) {
    use admin::domain::admin_state::{AdminState, Eligibility, EnrollmentPurpose, SecurityEpoch};
    use kernel::ports::clock::Clock;
    let now = f.clock.now().await.unwrap();
    let (eligibility, epoch, intent) = match purpose {
        EnrollmentPurpose::Addition => (Eligibility::Invited, 0, "addition"),
        EnrollmentPurpose::Recovery => (Eligibility::Recovering, 1, "recovery"),
    };
    let actor = AdminState::new(
        f.services.ids.next_admin_id().await.unwrap(),
        Eligibility::Active,
        SecurityEpoch::new(0),
    );
    let mut target = AdminState::new(
        f.services.ids.next_admin_id().await.unwrap(),
        eligibility,
        SecurityEpoch::new(epoch),
    );
    target
        .authorize_enrollment(
            &actor,
            purpose,
            target.epoch(),
            now,
            now + time::Duration::minutes(5),
        )
        .unwrap();
    target
        .check_enrollment(target.id(), purpose, target.epoch(), now)
        .unwrap();
    f.store.seed(|s| {
        s.admin_identities.insert([1; 32], target.id());
        s.admins.insert(actor.id(), actor);
        s.admins.insert(target.id(), target);
    });
    (intent, SecurityEpoch::new(epoch))
}

async fn browser_form(app: &axum::Router) -> (String, String) {
    let page = app
        .clone()
        .oneshot(
            loopback_request("/console/sign-in")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    let cookie = page.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let html =
        String::from_utf8(to_bytes(page.into_body(), 65536).await.unwrap().to_vec()).unwrap();
    let csrf = html
        .split("name=\"csrf_token\" value=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    (cookie, csrf.to_owned())
}

async fn authorized_otp_handoff(purpose: admin::domain::admin_state::EnrollmentPurpose) {
    let f = support::Fixture::new();
    let (intent, epoch) = authorized_target(&f, purpose).await;
    let app = web::console::access_router(
        f.services.clone(),
        f.catalog(),
        f.csrf(),
        CookieSecurityPolicy::loopback_insecure_dev(),
    );
    let (cookie, csrf) = browser_form(&app).await;
    let post = |path, extra: &str| {
        loopback_request(path)
            .method("POST")
            .header(header::COOKIE, &cookie)
            .header(header::ORIGIN, support::ORIGIN)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(format!(
                "csrf_token={csrf}&phone=%2B989120000001&purpose={intent}{extra}"
            )))
            .unwrap()
    };
    let response = app
        .clone()
        .oneshot(post("/console/sign-in/request-code", ""))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert!(
        f.sms.captured().is_empty(),
        "a receipt does not await a provider"
    );
    assert!(
        support::factor_fixture::otp_service(&f)
            .process_one()
            .await
            .unwrap()
    );
    let messages = f.sms.captured();
    assert_eq!(
        messages.len(),
        1,
        "authorized enrollment request must submit one OTP"
    );
    let code = std::str::from_utf8(messages[0].code.expose()).unwrap();
    let verified = app
        .clone()
        .oneshot(post(
            "/console/sign-in/verify-code",
            &format!("&code={code}"),
        ))
        .await
        .unwrap();
    assert_eq!(verified.status(), StatusCode::SEE_OTHER);
    let location = verified.headers()[header::LOCATION].to_str().unwrap();
    assert_eq!(location.split('?').next(), Some("/console/access/enrol"));
    let proof = verified.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    let page = app
        .oneshot(
            loopback_request(location)
                .header(header::COOKIE, format!("{cookie}; {proof}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(page.headers()[header::CACHE_CONTROL], "no-store");
    let s = f.store.try_read_committed().unwrap();
    assert!(s.admin_sessions.is_empty() && s.admin_credentials.is_empty());
    let binding = s.admin_pending.values().next().unwrap().state().binding();
    assert_eq!(
        binding.purpose,
        admin::domain::auth_state::AuthPurpose::Enrollment(purpose)
    );
    assert_eq!(binding.epoch, epoch);
}

#[tokio::test]
async fn authorized_invitation_otp_handoff() {
    authorized_otp_handoff(admin::domain::admin_state::EnrollmentPurpose::Addition).await;
}

#[tokio::test]
async fn authorized_recovery_otp_handoff() {
    authorized_otp_handoff(admin::domain::admin_state::EnrollmentPurpose::Recovery).await;
}

#[tokio::test]
async fn ingress_identifies_the_same_client_for_otp_send_and_verify() {
    use admin::ports::rate_limit_repository::{RateLimitKey, RateLimitPurpose, RateLimitScope};
    use web::console::request_context::{TrustedProxyPeers, require_ingress};
    for proxied in [true, false] {
        let f = support::Fixture::new();
        let mut app = web::console::access_router(
            f.services.clone(),
            f.catalog(),
            f.csrf(),
            CookieSecurityPolicy::loopback_insecure_dev(),
        );
        if proxied {
            app = app.layer(axum::middleware::from_fn_with_state(
                TrustedProxyPeers::parse("127.0.0.1").unwrap(),
                require_ingress,
            ));
        }
        let page = app
            .clone()
            .oneshot(
                loopback_request("/console/sign-in")
                    .header("x-real-ip", "::1")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(page.status(), StatusCode::OK);
        let cookie = page.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned();
        let markup =
            String::from_utf8(to_bytes(page.into_body(), 65536).await.unwrap().to_vec()).unwrap();
        let csrf = markup
            .split("name=\"csrf_token\" value=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap();
        for (path, purpose) in [
            ("request-code", RateLimitPurpose::Send),
            ("verify-code", RateLimitPurpose::Verify),
        ] {
            for (header_value, digest) in [
                ("bad", 0),
                ("127.0.0.2", 202),
                ("::ffff:127.0.0.2", 202),
                ("0:0:0:0:0:0:0:1", 203),
            ] {
                let response = app
                    .clone()
                    .oneshot(
                        loopback_request(&format!("/console/sign-in/{path}"))
                            .method("POST")
                            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                            .header(header::ORIGIN, support::ORIGIN)
                            .header(header::COOKIE, &cookie)
                            .header("x-real-ip", header_value)
                            .body(Body::from(format!(
                                "csrf_token={csrf}&phone=%2B989120000001&code=000000"
                            )))
                            .unwrap(),
                    )
                    .await
                    .unwrap();
                let snapshot = f.store.try_read_committed().unwrap();
                if proxied && digest == 0 {
                    assert_eq!(response.status(), StatusCode::FORBIDDEN);
                    assert!(!snapshot.rate_limits.keys().any(|k| k.purpose() == purpose));
                    continue;
                }
                let expected = if proxied { digest } else { 201 };
                assert!(snapshot.rate_limits.contains_key(&RateLimitKey::new(
                    RateLimitScope::Origin,
                    purpose,
                    [expected; 32]
                )));
                assert!(snapshot.rate_limits.contains_key(&RateLimitKey::new(
                    RateLimitScope::Subject,
                    purpose,
                    [1; 32]
                )));
            }
            let snapshot = f.store.try_read_committed().unwrap();
            assert_eq!(
                snapshot
                    .rate_limits
                    .keys()
                    .filter(|k| k.purpose() == purpose && k.scope() == RateLimitScope::Origin)
                    .count(),
                if proxied { 2 } else { 1 }
            );
        }
    }
}

#[tokio::test]
async fn issued_sign_in_form_accepts_same_origin_post_and_rejects_forgery() {
    let fixture = support::Fixture::new();
    let app = web::console::access_router(
        fixture.services.clone(),
        fixture.catalog(),
        fixture.csrf(),
        CookieSecurityPolicy::loopback_insecure_dev(),
    );
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/console/sign-in?lang=en")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let cookie = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|value| value.to_str().unwrap().split(';').next().unwrap())
        .collect::<Vec<_>>()
        .join("; ");
    let body = String::from_utf8(
        to_bytes(response.into_body(), 65536)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    let csrf = body
        .split("name=\"csrf_token\" value=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    assert!(!csrf.is_empty());
    let post = |origin: &str, token: Option<&str>| {
        let mut fields = "phone=%2B989120000001&lang=en".to_owned();
        if let Some(token) = token {
            fields.push_str("&csrf_token=");
            fields.push_str(token);
        }
        Request::builder()
            .method("POST")
            .uri("/console/sign-in/request-code")
            .header(header::ORIGIN, origin)
            .header(header::COOKIE, &cookie)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                [127, 0, 0, 1],
                48000,
            ))))
            .body(Body::from(fields))
            .unwrap()
    };
    for request in [
        post(support::ORIGIN, None),
        post(support::ORIGIN, Some("invalid")),
        post("https://untrusted.example", Some(csrf)),
    ] {
        assert_eq!(
            app.clone().oneshot(request).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
    }
    let mut missing_peer = post(support::ORIGIN, Some(csrf));
    missing_peer
        .extensions_mut()
        .remove::<axum::extract::ConnectInfo<std::net::SocketAddr>>();
    assert_eq!(
        app.clone().oneshot(missing_peer).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    let response = app
        .clone()
        .oneshot(post(support::ORIGIN, Some(csrf)))
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::SEE_OTHER,
        "issued browser form must work without test-injected CsrfContext or OriginBinding"
    );
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let location = response.headers()[header::LOCATION].to_str().unwrap();
    assert!(location.starts_with("/console/sign-in/verify-code"));
    let committed = fixture.store.try_read_committed().unwrap();
    assert!(committed.admin_sessions.is_empty());
    assert!(committed.admin_pending.is_empty());
}
