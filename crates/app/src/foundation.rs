//! Delivered Console and API router assembly under shared transport limits and CSP.

use std::sync::Arc;

use admin::ports::health_probe::HealthProbe;
use axum::Router;
use axum::middleware;
use identity::application::services::IdentityServices;
use kernel::locale::Locale;
use web::api::docs::{build_api_and_docs_router, build_api_and_docs_router_admin};
use web::api::openapi::SchemaAccessPolicy;
use web::console::{ConsoleServices, access_router};
use web::i18n::{ConsoleCatalog, I18nError};
use web::identity::signin::{AccountDestinations, IdentityWeb};
use web::middleware::body_limit::{BodyLimitState, enforce_body_limit_middleware};
use web::middleware::concurrency_limit::{
    ConcurrencyLimitState, enforce_concurrency_limit_middleware,
};
use web::middleware::csp::apply_csp_middleware;
use web::security::CookieSecurityPolicy;
use web::security::{CsrfProtectionState, SecurityPolicyError, enforce_csrf_middleware};
use web::shell::shell_router_with_cookies;

use crate::config::RuntimeEnvironment;
use crate::transport_policy::TransportPolicy;

/// Errors returned while constructing the foundational HTTP router.
#[derive(Debug, thiserror::Error)]
pub enum FoundationError {
    /// Fluent catalog initialization failed.
    #[error("failed to load Fluent console catalog: {0}")]
    Catalog(#[from] I18nError),
    /// Origin/CSRF security policy validation failed.
    #[error("invalid console origin security policy: {0}")]
    SecurityPolicy(#[from] SecurityPolicyError),
}

/// Assembles the delivered foundational Axum router without registering any unbuilt
/// authentication or management routes.
///
/// # Errors
///
/// Returns [`FoundationError`] if the Fluent catalog or origin policy fails validation.
pub fn build_foundation_router(
    environment: RuntimeEnvironment,
    transport_policy: TransportPolicy,
    expected_origin: &str,
    health_probe: Arc<dyn HealthProbe>,
    access_services: ConsoleServices,
    identity_services: IdentityServices,
) -> Result<Router, FoundationError> {
    let csrf_catalog = ConsoleCatalog::load_authoritative()?;
    let shell_catalog = ConsoleCatalog::load_authoritative()?;
    let shared_catalog = Arc::new(ConsoleCatalog::load_authoritative()?);
    let schema_policy = match environment {
        RuntimeEnvironment::Development | RuntimeEnvironment::Staging => {
            SchemaAccessPolicy::NonProductionOpen
        }
        RuntimeEnvironment::Production => SchemaAccessPolicy::ProductionAdminRequired,
    };

    let csrf_state = CsrfProtectionState::new(expected_origin, csrf_catalog, Locale::Fa)?;
    let cookies = if environment == RuntimeEnvironment::Production {
        CookieSecurityPolicy::production()
    } else {
        CookieSecurityPolicy::loopback_insecure_dev()
    };
    let console = shell_router_with_cookies(shell_catalog, cookies)
        .layer(middleware::from_fn_with_state(
            csrf_state.clone(),
            enforce_csrf_middleware,
        ))
        .layer(middleware::from_fn_with_state(
            web::console::request_context::BrowserContextState {
                services: access_services.clone(),
                cookies,
            },
            web::console::request_context::browser_context,
        ));
    let registry =
        web::console::registry_router(access_services.clone(), csrf_state.clone(), cookies)
            .merge(web::console::changes::change_publication_router(
                access_services.clone(),
                csrf_state.clone(),
                cookies,
            ))
            .merge(
                web::console::publications::publications_router(
                    access_services.clone(),
                    csrf_state.clone(),
                    cookies,
                )
                .route_layer(middleware::from_fn_with_state(
                    cookies,
                    web::console::guard::console_navigation,
                )),
            )
            .merge(web::console::preferences::preferences_router(
                csrf_state.clone(),
                cookies,
            ))
            .layer(middleware::from_fn_with_state(
                web::console::request_context::BrowserContextState {
                    services: access_services.clone(),
                    cookies,
                },
                web::console::request_context::browser_context,
            ));
    let identity =
        identity_panels_router(&access_services, identity_services, &csrf_state, cookies)?;
    let access = access_router(
        access_services.clone(),
        ConsoleCatalog::load_authoritative()?,
        csrf_state,
        cookies,
    );

    let (api_and_docs, _doc) = if environment == RuntimeEnvironment::Production {
        build_api_and_docs_router_admin(health_probe, access_services, cookies)
    } else {
        build_api_and_docs_router(health_probe, schema_policy)
    };

    let body_limit_state = BodyLimitState::new(
        transport_policy.max_body_bytes(),
        Arc::clone(&shared_catalog),
        Locale::Fa,
    );
    let concurrency_state =
        ConcurrencyLimitState::new(transport_policy.max_inflight(), shared_catalog, Locale::Fa);

    let router = console
        .merge(access)
        .merge(registry)
        .merge(identity)
        .merge(api_and_docs)
        .layer(middleware::from_fn_with_state(
            body_limit_state,
            enforce_body_limit_middleware,
        ))
        .layer(middleware::from_fn_with_state(
            concurrency_state,
            enforce_concurrency_limit_middleware,
        ))
        .layer(middleware::from_fn(apply_csp_middleware));

    Ok(router)
}

/// Assembles the Feature-002 panels: the end-user identity surface and the staff review
/// channel. They register disjoint routes, so merging them before the console mounts
/// preserves each channel's own guards.
fn identity_panels_router(
    access_services: &ConsoleServices,
    identity_services: IdentityServices,
    csrf_state: &CsrfProtectionState,
    cookies: CookieSecurityPolicy,
) -> Result<Router, FoundationError> {
    let review = phone_change_review_router(
        access_services,
        identity_services.clone(),
        csrf_state,
        cookies,
    )?;
    let panel = IdentityWeb::new(
        identity_services,
        ConsoleCatalog::load_authoritative()?,
        csrf_state.clone(),
        Locale::Fa,
        Arc::new(AccountDestinations),
    )
    .router();
    Ok(panel.merge(review))
}

/// The staff review channel for lost-number phone changes. Mounted on the protected
/// Console authority: browser context establishes the CSRF secret, `AdminGuard` requires a
/// completed second factor, and the CSRF middleware runs at review-route level so no
/// end-user cookie or posted actor can confer staff authority.
fn phone_change_review_router(
    access_services: &ConsoleServices,
    identity_services: IdentityServices,
    csrf_state: &CsrfProtectionState,
    cookies: CookieSecurityPolicy,
) -> Result<Router, FoundationError> {
    Ok(web::identity::support::review_router(
        web::identity::support::SupportOperatorState {
            services: access_services.clone(),
            identity: identity_services,
            catalog: Arc::new(ConsoleCatalog::load_authoritative()?),
            cookies,
        },
        csrf_state.clone(),
    )
    .route_layer(middleware::from_fn_with_state(
        web::console::guard::AdminGuard::new(access_services.clone(), cookies),
        web::console::guard::require_admin,
    ))
    .layer(middleware::from_fn_with_state(
        web::console::request_context::BrowserContextState {
            services: access_services.clone(),
            cookies,
        },
        web::console::request_context::browser_context,
    )))
}
