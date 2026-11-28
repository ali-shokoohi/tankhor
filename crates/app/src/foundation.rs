//! Delivered Console and API router assembly under shared transport limits and CSP.

use std::sync::Arc;

use admin::ports::health_probe::HealthProbe;
use axum::Router;
use axum::middleware;
use kernel::locale::Locale;
use web::api::docs::{build_api_and_docs_router, build_api_and_docs_router_admin};
use web::api::openapi::SchemaAccessPolicy;
use web::console::{ConsoleServices, access_router};
use web::i18n::{ConsoleCatalog, I18nError};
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
