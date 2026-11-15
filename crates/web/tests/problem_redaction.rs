//! T436: error responses never echo secret canaries or claim success after failure.

mod support;

use std::sync::Arc;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
    middleware,
    response::IntoResponse,
    routing::get,
};
use kernel::error::{DomainError, ErrorCode};
use testkit::fakes::audit_repository::FakeAuditRepository;
use tower::ServiceExt;
use web::{
    api::problem::{PROBLEM_CONTENT_TYPE, ProblemDetails, ProblemResponse},
    console::{
        auth::{OriginBinding, request_code_router},
        guard::{AdminGuard, require_admin},
    },
    security::{CookieKind, CookieSecurityPolicy, CsrfContext},
};

const PHONE: &str = "989120000001";
const KEY: &str = "sk_live_Zx9Q7TtKey";
const TOTP: &str = "JBSWY3DPEHPK3PXP";
const PAYMENT: &str = "4111111111111111";
const CODE: &str = "987001";

const CANARIES: [&str; 5] = [PHONE, KEY, TOTP, PAYMENT, CODE];

fn assert_clean(label: &str, text: &str) {
    for canary in CANARIES {
        assert!(!text.contains(canary), "{label} leaked `{canary}`: {text}");
    }
}

async fn text(response: axum::response::Response) -> String {
    String::from_utf8(
        to_bytes(response.into_body(), 65536)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap()
}

#[tokio::test]
async fn problem_responses_never_echo_secret_canaries() {
    let fixture = support::Fixture::new();
    let cookies = CookieSecurityPolicy::production();

    // JSON: the guard rejection and the generic mapper must not echo secret-bearing paths.
    let guarded = Router::new()
        .route(
            "/api/v1/{*rest}",
            get(|| async { StatusCode::OK.into_response() }),
        )
        .route_layer(middleware::from_fn_with_state(
            AdminGuard::new(fixture.services.clone(), cookies),
            require_admin,
        ));
    let hostile =
        format!("/api/v1/keys/{KEY}/phone/{PHONE}/totp/{TOTP}/card/{PAYMENT}/c%6Fde/{CODE}");
    let response = guarded
        .oneshot(Request::get(&hostile).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        PROBLEM_CONTENT_TYPE
    );
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let body = text(response).await;
    assert_clean("guard problem", &body);
    let problem: ProblemDetails = serde_json::from_str(&body).unwrap();
    assert!(problem.instance.starts_with("/api/v1/keys/"), "{body}");
    assert!(problem.instance.ends_with("/:redacted"), "{body}");

    for error in [
        DomainError::unavailable(ErrorCode::PrerequisiteUnavailable),
        DomainError::unknown_commit(ErrorCode::CommitOutcomeUnknown),
        DomainError::validation(ErrorCode::InvalidValue),
    ] {
        let response = ProblemResponse::from_domain_error(&error, hostile.clone()).into_response();
        assert!(response.status().is_client_error() || response.status().is_server_error());
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            PROBLEM_CONTENT_TYPE
        );
        assert_clean("mapped problem", &text(response).await);
    }

    // HTML: a failed audit append must roll the request back, never report success,
    // and never echo the submitted secrets.
    let audit = Arc::new(FakeAuditRepository::new(fixture.store.clone()));
    let mut services = fixture.services.clone();
    services.audit = audit.clone();
    audit.fail_next_append();
    let browser = {
        use admin::ports::admin_authenticator::{AdminAuthenticator, TokenPurpose};
        let token = fixture
            .authenticator
            .issue_token(TokenPurpose::Browser)
            .await
            .unwrap();
        String::from_utf8(token.expose().to_vec()).unwrap()
    };
    seed_active_admin(&fixture).await;
    let app = request_code_router(services, fixture.csrf(), cookies);
    let mut request = Request::post("/console/sign-in/request-code")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::ORIGIN, support::ORIGIN)
        .header(
            header::COOKIE,
            format!(
                "{}={browser}",
                CookieKind::PrimaryCeremony.cookie_name(cookies)
            ),
        )
        .body(Body::from(format!(
            "phone=%2B{PHONE}&csrf_token={}&lang=en&return=%2Fconsole%2F{KEY}%3Fcode%3D{CODE}",
            support::CSRF
        )))
        .unwrap();
    request.extensions_mut().insert(OriginBinding(
        admin::domain::auth_state::BindingDigest::new([8; 32]),
    ));
    request
        .extensions_mut()
        .insert(CsrfContext::new(support::CSRF));
    let response = app.oneshot(request).await.unwrap();
    assert!(
        response.status().is_client_error() || response.status().is_server_error(),
        "audit failure must not look successful: {}",
        response.status()
    );
    assert!(!response.headers().contains_key(header::LOCATION));
    assert!(!response.headers().contains_key(header::SET_COOKIE));
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_clean("html error", &text(response).await);
    let committed = fixture.store.try_read_committed().unwrap();
    assert!(committed.admin_otps.is_empty());
    assert!(committed.audit_entries.is_empty());
}

async fn seed_active_admin(fixture: &support::Fixture) {
    use admin::{
        domain::{
            admin_state::{AdminState, Eligibility, SecurityEpoch},
            secrets::SecretBytes,
        },
        ports::admin_authenticator::AdminAuthenticator,
    };
    let id = fixture.services.ids.next_admin_id().await.unwrap();
    let identity = fixture
        .authenticator
        .identity_digest(SecretBytes::new(format!("+{PHONE}").into_bytes()))
        .await
        .unwrap();
    fixture.store.seed(|state| {
        state.admins.insert(
            id,
            AdminState::new(id, Eligibility::Active, SecurityEpoch::new(0)),
        );
        state.admin_identities.insert(*identity.as_bytes(), id);
    });
}
