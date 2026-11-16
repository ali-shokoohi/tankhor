//! Presentation preference handling (`POST /console/preferences`).
//! FR-025, FR-026, FR-UX-02, FR-UX-03, AC-ADM-026, AC-ADM-027.
//!
//! Locale and theme are non-authoritative presentation state. The handler never calls an
//! application service, so a switch can neither save, approve nor publish business data.

use std::fmt::Write as _;
use std::sync::Arc;

use axum::{
    Router,
    body::Bytes,
    extract::{Extension, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::post,
};
use kernel::locale::{Locale, Theme};

use super::{
    auth::cookie,
    changes::{first_field, no_store, parse_form_fields, render_html},
};
use crate::{
    i18n::ConsoleCatalog,
    preferences::CarriedFormState,
    security::{
        CookieKind, CookieSecurityPolicy, CsrfContext, CsrfProtectionState,
        enforce_csrf_middleware, format_cookie_header,
    },
    shell::{ShellPreferences, ShellView},
};

const CONSOLE_ROOT: &str = "/console";

#[derive(Clone)]
struct PreferencesState {
    catalog: Arc<ConsoleCatalog>,
    cookies: CookieSecurityPolicy,
}

/// Build the CSRF- and origin-protected preference route.
///
/// # Panics
///
/// Panics at startup if the authoritative console catalog cannot be loaded.
pub fn preferences_router(csrf: CsrfProtectionState, cookies: CookieSecurityPolicy) -> Router {
    Router::new()
        .route("/console/preferences", post(post_preferences))
        .route_layer(middleware::from_fn_with_state(
            csrf,
            enforce_csrf_middleware,
        ))
        .with_state(PreferencesState {
            catalog: Arc::new(
                ConsoleCatalog::load_authoritative().expect("authoritative console catalog"),
            ),
            cookies,
        })
}

/// Manual locale/theme choice previously stored by the preference cookie, if valid.
#[must_use]
pub fn stored_preferences(
    headers: &HeaderMap,
    cookies: CookieSecurityPolicy,
) -> Option<ShellPreferences> {
    let raw = cookie(headers, CookieKind::Preference.cookie_name(cookies))?;
    let (locale, theme) = raw.split_once('-')?;
    Some(ShellPreferences::new(
        locale.parse().ok()?,
        theme.parse().ok()?,
    ))
}

async fn post_preferences(
    State(state): State<PreferencesState>,
    Extension(context): Extension<CsrfContext>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let fields = parse_form_fields(&body);
    let carried = CarriedFormState::from_form_body(&body);
    let return_to = safe_return_path(first_field(&fields, "return_to"));
    let locale = first_field(&fields, "lang").and_then(|raw| raw.parse::<Locale>().ok());
    let theme = first_field(&fields, "theme").and_then(|raw| raw.parse::<Theme>().ok());

    let (Some(locale), Some(theme)) = (locale, theme) else {
        let stored = stored_preferences(&headers, state.cookies).unwrap_or_default();
        let shown = ShellPreferences::new(
            locale.unwrap_or_else(|| stored.locale()),
            theme.unwrap_or_else(|| stored.theme()),
        );
        return invalid_choice(&state, shown, &context, return_to, &carried);
    };

    let value = format!("{}-{}", locale.as_tag(), theme.as_str());
    let Ok(set_cookie) = format_cookie_header(CookieKind::Preference, &value, state.cookies) else {
        return no_store(StatusCode::INTERNAL_SERVER_ERROR.into_response());
    };
    let Ok(set_cookie) = HeaderValue::from_str(&set_cookie) else {
        return no_store(StatusCode::INTERNAL_SERVER_ERROR.into_response());
    };
    let Ok(location) = HeaderValue::from_str(&redirect_target(
        return_to,
        ShellPreferences::new(locale, theme),
        &carried,
    )) else {
        return no_store(StatusCode::INTERNAL_SERVER_ERROR.into_response());
    };

    let mut response = StatusCode::SEE_OTHER.into_response();
    response.headers_mut().insert(header::LOCATION, location);
    response
        .headers_mut()
        .append(header::SET_COOKIE, set_cookie);
    no_store(response)
}

fn invalid_choice(
    state: &PreferencesState,
    shown: ShellPreferences,
    context: &CsrfContext,
    return_to: &str,
    carried: &CarriedFormState,
) -> Response {
    let token = String::from_utf8_lossy(context.expected_bytes()).into_owned();
    let page = state
        .catalog
        .format(shown.locale(), "validation-invalid-value", &[])
        .and_then(|alert| {
            ShellView::foundation(&state.catalog, shown, &token, None)
                .map(|view| view.with_preference_context(return_to, carried, Some(alert)))
        });
    match page {
        Ok(view) => render_html(StatusCode::UNPROCESSABLE_ENTITY, &view),
        Err(_) => no_store(StatusCode::INTERNAL_SERVER_ERROR.into_response()),
    }
}

/// Same-origin console path only; anything else falls back to the console root.
fn safe_return_path(candidate: Option<&str>) -> &str {
    let Some(path) = candidate else {
        return CONSOLE_ROOT;
    };
    let allowed = path
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.'));
    let in_console = path == CONSOLE_ROOT
        || path
            .strip_prefix(CONSOLE_ROOT)
            .is_some_and(|rest| rest.starts_with('/'));
    if allowed && in_console && !path.contains("..") && !path.contains("//") {
        path
    } else {
        CONSOLE_ROOT
    }
}

fn redirect_target(path: &str, chosen: ShellPreferences, carried: &CarriedFormState) -> String {
    let mut target = format!(
        "{path}?lang={}&theme={}",
        chosen.locale().as_tag(),
        chosen.theme().as_str()
    );
    for (name, value) in carried.fields() {
        target.push('&');
        target.push_str(name);
        target.push('=');
        percent_encode_into(&mut target, value);
    }
    target
}

fn percent_encode_into(out: &mut String, value: &str) {
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
}
