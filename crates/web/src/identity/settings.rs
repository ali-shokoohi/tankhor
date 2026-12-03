//! Account preferences delivery. Locale and theme live with the identity account only;
//! nothing here reads or writes any content surface, so an incomplete content setup can
//! never block changing them.

use askama::Template;
use axum::{
    Form,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
};
use identity::{application::settings::IdentitySettings, ports::Preferences};
use kernel::{error::ErrorCode, locale::Theme};
use serde::Deserialize;

use super::signin::{
    FLOW, IdentityWeb, SESSION, SIGN_IN, bearer_cookie, is_hx, language, navigate, sensitive,
    unavailable,
};

#[derive(Template)]
#[template(path = "identity/settings.html")]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one flag per template render slot"
)]
struct SettingsView {
    lang: &'static str,
    dir: &'static str,
    theme: &'static str,
    hx: bool,
    title: String,
    heading: String,
    locale_label: String,
    theme_label: String,
    save: String,
    locale_fa: bool,
    locale_en: bool,
    theme_light: bool,
    theme_dark: bool,
    theme_system: bool,
    theme_light_option: String,
    theme_dark_option: String,
    theme_system_option: String,
    csrf: String,
    error_id: Option<&'static str>,
    error_message: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct SettingsForm {
    #[serde(default, rename = "csrf_token")]
    _csrf: String,
    #[serde(default)]
    locale: String,
    #[serde(default)]
    theme: String,
}

pub(super) async fn page(State(web): State<IdentityWeb>, headers: HeaderMap) -> Response {
    let hx = is_hx(&headers);
    let (Some(bearer), Some(flow)) = (
        bearer_cookie(&headers, SESSION),
        bearer_cookie(&headers, FLOW),
    ) else {
        return navigate(SIGN_IN, hx);
    };
    let context = match web.services.change_context(&bearer).await {
        Ok(Some(context)) => context,
        Ok(None) => return navigate(SIGN_IN, hx),
        Err(_) => return unavailable(),
    };
    let Ok(csrf) = web.csrf_token(&flow).await else {
        return unavailable();
    };
    render(
        &web,
        hx,
        context.locale,
        context.theme,
        &csrf,
        StatusCode::OK,
        None,
    )
}

pub(super) async fn update(
    State(web): State<IdentityWeb>,
    headers: HeaderMap,
    Form(form): Form<SettingsForm>,
) -> Response {
    let hx = is_hx(&headers);
    let (Some(bearer), Some(flow)) = (
        bearer_cookie(&headers, SESSION),
        bearer_cookie(&headers, FLOW),
    ) else {
        return navigate(SIGN_IN, hx);
    };
    let context = match web.services.change_context(&bearer).await {
        Ok(Some(context)) => context,
        Ok(None) => return navigate(SIGN_IN, hx),
        Err(_) => return unavailable(),
    };
    let Ok(csrf) = web.csrf_token(&flow).await else {
        return unavailable();
    };
    let (Some(locale), Some(theme)) = (parse_locale(&form.locale), parse_theme(&form.theme)) else {
        return render(
            &web,
            hx,
            context.locale,
            context.theme,
            &csrf,
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("invalid-preference"),
        );
    };
    let settings = IdentitySettings {
        access: web.services.access(),
    };
    match settings
        .update(&bearer, context.version, Preferences { locale, theme })
        .await
    {
        Ok(Some(_)) => render(&web, hx, locale, theme, &csrf, StatusCode::OK, None),
        Ok(None) => navigate(SIGN_IN, hx),
        Err(error) if error.code() == ErrorCode::StaleRevision => render(
            &web,
            hx,
            context.locale,
            context.theme,
            &csrf,
            StatusCode::CONFLICT,
            Some("invalid-preference"),
        ),
        Err(_) => unavailable(),
    }
}

#[allow(clippy::too_many_arguments, reason = "every value is one render slot")]
fn render(
    web: &IdentityWeb,
    hx: bool,
    locale: kernel::locale::Locale,
    theme: Theme,
    csrf: &str,
    status: StatusCode,
    error_id: Option<&'static str>,
) -> Response {
    let label = |key: &str| web.catalog.format(locale, key, &[]).unwrap_or_default();
    let (lang, dir) = language(locale);
    let view = SettingsView {
        lang,
        dir,
        theme: theme.as_str(),
        hx,
        title: label("identity-settings-title"),
        heading: label("identity-settings-title"),
        locale_label: label("identity-settings-locale"),
        theme_label: label("identity-settings-theme"),
        save: label("identity-settings-save"),
        locale_fa: locale == kernel::locale::Locale::Fa,
        locale_en: locale == kernel::locale::Locale::En,
        theme_light: theme == Theme::Light,
        theme_dark: theme == Theme::Dark,
        theme_system: theme == Theme::System,
        theme_light_option: label("theme-light"),
        theme_dark_option: label("theme-dark"),
        theme_system_option: label("theme-system"),
        csrf: csrf.to_owned(),
        error_id,
        error_message: error_id.map(|id| label(&format!("identity-error-{id}"))),
    };
    let Ok(body) = view.render() else {
        return unavailable();
    };
    sensitive((status, [("X-Tankhor-Identity-Panel", "1")], Html(body)).into_response())
}

#[must_use]
fn parse_locale(value: &str) -> Option<kernel::locale::Locale> {
    match value {
        "fa" => Some(kernel::locale::Locale::Fa),
        "en" => Some(kernel::locale::Locale::En),
        _ => None,
    }
}

#[must_use]
fn parse_theme(value: &str) -> Option<Theme> {
    match value {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        "system" => Some(Theme::System),
        _ => None,
    }
}
