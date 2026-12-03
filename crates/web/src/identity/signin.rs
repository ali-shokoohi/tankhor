//! Browser delivery for end-user sign-in. Selection and authorization stay in identity.

use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
};

use askama::Template;
use axum::{
    Extension, Form, Router,
    body::{Body, to_bytes},
    extract::{ConnectInfo, DefaultBodyLimit, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware,
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use identity::{
    application::{
        origins::Handoff,
        request_otp::{SendRequest, SendResult, SendStep},
        services::IdentityServices,
        verify_otp::{VerifyInput, VerifyResult},
    },
    domain::{
        origin::{AccountSection, Effect, Intent, Origin, PriorSelection},
        phone::normalize_phone,
    },
    ports::{Bearer, BindingDigest, EncryptedPhone, OperationKey, SignedOrigin},
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{AccountId, UserChallengeId},
    locale::Locale,
};
use serde::Deserialize;

use super::{account, phone, privacy, settings, support};
use crate::{
    console::request_context::VerifiedClientIp,
    i18n::ConsoleCatalog,
    middleware::csp::apply_csp_middleware,
    security::{CsrfContext, CsrfProtectionState, enforce_csrf_middleware},
};

pub(super) const FLOW: &str = "__Host-tankhor_identity_flow";
pub(super) const BROWSER: &str = "__Host-tankhor_identity_browser";
const RESUME: &str = "__Host-tankhor_identity_resume";
pub const SESSION: &str = "__Host-tankhor_user_session";
const MAX_FORM_BYTES: usize = 4096;
const ACCOUNT: &str = "/account";
pub(super) const SIGN_IN: &str = "/sign-in";

#[derive(Clone, Copy)]
pub struct TrustedNetwork(pub IpAddr);

pub trait IdentityDestinations: Send + Sync {
    fn resume_path(
        &self,
        account: AccountId,
        intent: &Intent,
        effect: Effect,
    ) -> Option<&'static str>;
    fn cancelled(&self, previous: &PriorSelection, hx: bool) -> Response;
}

pub struct AccountDestinations;

impl IdentityDestinations for AccountDestinations {
    fn resume_path(&self, _: AccountId, intent: &Intent, effect: Effect) -> Option<&'static str> {
        matches!(
            (intent, effect),
            (Intent::Account(AccountSection::Account), Effect::Navigate)
        )
        .then_some(ACCOUNT)
    }

    fn cancelled(&self, _: &PriorSelection, hx: bool) -> Response {
        navigate("/", hx)
    }
}

#[derive(Clone)]
pub struct IdentityWeb {
    pub(super) services: IdentityServices,
    pub(super) catalog: Arc<ConsoleCatalog>,
    csrf: CsrfProtectionState,
    pub(super) locale: Locale,
    destinations: Arc<dyn IdentityDestinations>,
}

impl IdentityWeb {
    #[must_use]
    pub fn new(
        services: IdentityServices,
        catalog: ConsoleCatalog,
        csrf: CsrfProtectionState,
        locale: Locale,
        destinations: Arc<dyn IdentityDestinations>,
    ) -> Self {
        Self {
            services,
            catalog: Arc::new(catalog),
            csrf,
            locale,
            destinations,
        }
    }

    pub fn router(&self) -> Router {
        Router::new()
            .route(SIGN_IN, get(sign_in))
            .route("/sign-in/send", post(send))
            .route("/sign-in/resend", post(resend))
            .route("/sign-in/verify", post(verify))
            .route("/sign-in/cancel", post(cancel))
            .route(ACCOUNT, get(account::page))
            .route("/account/sign-out", post(account::sign_out))
            .route("/account/privacy", get(privacy::review))
            .route("/account/privacy/confirm", post(privacy::confirm))
            .route(
                "/account/settings",
                get(settings::page).post(settings::update),
            )
            .route("/account/phone", get(phone::page))
            .route("/account/phone/send-old", post(phone::send_old))
            .route("/account/phone/send-new", post(phone::send_new))
            .route("/account/phone/confirm", post(phone::confirm))
            .route("/account/phone/support", get(support::direction))
            .route("/account/phone/support/request", post(support::request))
            .route("/account/phone/support/verify", post(support::verify))
            .route("/account/phone/support/complete", post(support::complete))
            .route("/static/identity.js", get(identity_js))
            .layer(middleware::from_fn_with_state(
                self.csrf.clone(),
                enforce_csrf_middleware,
            ))
            .layer(middleware::from_fn_with_state(
                self.clone(),
                browser_context,
            ))
            .layer(middleware::from_fn(bound_form))
            .layer(DefaultBodyLimit::max(MAX_FORM_BYTES))
            .layer(middleware::from_fn(apply_csp_middleware))
            .layer(middleware::from_fn(sensitive_context))
            .with_state(self.clone())
    }

    /// Render a sign-in prompt for a typed selection registered by the initiating screen.
    pub async fn prompt(&self, headers: &HeaderMap, origin: &Origin) -> Response {
        let response = self
            .start(headers, origin)
            .await
            .unwrap_or_else(|_| unavailable());
        sensitive(response)
    }

    async fn start(&self, headers: &HeaderMap, origin: &Origin) -> Result<Response, DomainError> {
        let browser = self.cookie_or_issue(headers, BROWSER).await?;
        let flow = self.cookie_or_issue(headers, FLOW).await?;
        let tab = self.services.browser_nonce().await?;
        let binding = self.binding(&browser, &tab).await?;
        let reference = self
            .services
            .origins()
            .capture(binding, origin, self.services.origin_lifetime)
            .await?;
        let mut view = SignInView::new(self, headers, &flow, &tab, &reference).await?;
        view.operation = self.operation().await?;
        let mut response = view.render(StatusCode::OK);
        set_cookie(&mut response, BROWSER, &hex(browser.expose()))?;
        set_cookie(&mut response, FLOW, &hex(flow.expose()))?;
        Ok(response)
    }

    /// Recheck current session and persisted disposition for the registered consumer.
    ///
    /// # Errors
    /// Refuses an unauthorized session, expired handoff or unregistered destination.
    pub async fn resume(&self, headers: &HeaderMap, path: &str) -> Result<Handoff, DomainError> {
        let browser = bearer_cookie(headers, BROWSER).ok_or_else(denied)?;
        let session = bearer_cookie(headers, SESSION).ok_or_else(denied)?;
        let (tab, reference) = cookie(headers, RESUME)
            .and_then(|value| value.split_once('.'))
            .ok_or_else(denied)?;
        let tab = parse_bearer(tab).ok_or_else(denied)?;
        let reference = signed(reference).ok_or_else(denied)?;
        self.services
            .origins()
            .resume(
                &self.services.access(),
                self.binding(&browser, &tab).await?,
                &reference,
                &session,
                |account, intent, effect| {
                    self.destinations.resume_path(account, intent, effect) == Some(path)
                },
            )
            .await
    }

    pub(super) async fn cookie_or_issue(
        &self,
        headers: &HeaderMap,
        name: &str,
    ) -> Result<Bearer, DomainError> {
        match bearer_cookie(headers, name) {
            Some(bearer) => Ok(bearer),
            None => self.services.browser_nonce().await,
        }
    }

    pub(super) async fn csrf_token(&self, flow: &Bearer) -> Result<String, DomainError> {
        Ok(hex(&self.services.csrf_token(flow).await?))
    }

    async fn binding(&self, browser: &Bearer, tab: &Bearer) -> Result<BindingDigest, DomainError> {
        self.services.browser_binding(browser, tab).await
    }

    async fn operation(&self) -> Result<String, DomainError> {
        Ok(hex(self.services.browser_nonce().await?.expose()))
    }

    async fn check_form(
        &self,
        headers: &HeaderMap,
        form: &SignInForm,
    ) -> Result<FormContext, DomainError> {
        let browser = bearer_cookie(headers, BROWSER).ok_or_else(denied)?;
        let flow = bearer_cookie(headers, FLOW).ok_or_else(denied)?;
        let tab = parse_bearer(&form.tab).ok_or_else(denied)?;
        let binding = self.binding(&browser, &tab).await?;
        let reference = signed(&form.origin).ok_or_else(denied)?;
        self.services.check_origin(binding, &reference).await?;
        Ok(FormContext {
            flow,
            tab,
            binding,
            reference,
        })
    }
}

async fn browser_context(
    State(web): State<IdentityWeb>,
    mut request: axum::extract::Request,
    next: middleware::Next,
) -> Response {
    request.extensions_mut().remove::<CsrfContext>();
    if let Some(flow) = bearer_cookie(request.headers(), FLOW) {
        let Ok(token) = web.csrf_token(&flow).await else {
            return unavailable();
        };
        request.extensions_mut().insert(CsrfContext::new(token));
    }
    if request.extensions().get::<TrustedNetwork>().is_none() {
        let peer = request
            .extensions()
            .get::<VerifiedClientIp>()
            .map(|client| client.0)
            .or_else(|| {
                request
                    .extensions()
                    .get::<ConnectInfo<SocketAddr>>()
                    .map(|peer| peer.0.ip())
            });
        if let Some(peer) = peer {
            request
                .extensions_mut()
                .insert(TrustedNetwork(peer.to_canonical()));
        }
    }
    next.run(request).await
}

async fn sensitive_context(request: axum::extract::Request, next: middleware::Next) -> Response {
    sensitive(next.run(request).await)
}

async fn bound_form(request: axum::extract::Request, next: middleware::Next) -> Response {
    if request.method() != axum::http::Method::POST {
        return next.run(request).await;
    }
    let (parts, body) = request.into_parts();
    match to_bytes(body, MAX_FORM_BYTES).await {
        Ok(bytes) => {
            next.run(axum::extract::Request::from_parts(parts, Body::from(bytes)))
                .await
        }
        Err(_) => StatusCode::PAYLOAD_TOO_LARGE.into_response(),
    }
}

pub(super) fn sensitive(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
        .headers_mut()
        .append(header::VARY, HeaderValue::from_static("HX-Request"));
    response
}

async fn identity_js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../static/identity.js"),
    )
}

async fn sign_in(State(web): State<IdentityWeb>, headers: HeaderMap) -> Response {
    web.prompt(
        &headers,
        &Origin::new(
            PriorSelection::SafeExit,
            Intent::Account(AccountSection::Account),
        ),
    )
    .await
}

#[derive(Deserialize)]
struct SignInForm {
    tab: String,
    origin: String,
    #[serde(default)]
    operation: String,
    #[serde(default)]
    phone: String,
    #[serde(default)]
    sealed_phone: String,
    #[serde(default)]
    challenge: String,
    #[serde(default)]
    code: String,
}

struct FormContext {
    flow: Bearer,
    tab: Bearer,
    binding: BindingDigest,
    reference: SignedOrigin,
}

async fn send(
    State(web): State<IdentityWeb>,
    network: Option<Extension<TrustedNetwork>>,
    headers: HeaderMap,
    Form(form): Form<SignInForm>,
) -> Response {
    send_for(web, network, headers, form, false).await
}

async fn resend(
    State(web): State<IdentityWeb>,
    network: Option<Extension<TrustedNetwork>>,
    headers: HeaderMap,
    Form(form): Form<SignInForm>,
) -> Response {
    send_for(web, network, headers, form, true).await
}

async fn send_for(
    web: IdentityWeb,
    network: Option<Extension<TrustedNetwork>>,
    headers: HeaderMap,
    form: SignInForm,
    is_resend: bool,
) -> Response {
    let Some(Extension(TrustedNetwork(network))) = network else {
        return StatusCode::FORBIDDEN.into_response();
    };
    send_form(&web, network, &headers, &form, is_resend)
        .await
        .unwrap_or_else(response_for)
}

async fn send_form(
    web: &IdentityWeb,
    network: IpAddr,
    headers: &HeaderMap,
    form: &SignInForm,
    is_resend: bool,
) -> Result<Response, DomainError> {
    let context = web.check_form(headers, form).await?;
    let operation = operation_key(&form.operation)?;
    let mut view = SignInView::from_form(web, headers, &context).await?;
    let phone = if is_resend {
        let sealed = decode_hex(&form.sealed_phone, 256)
            .map(EncryptedPhone::from_envelope)
            .ok_or_else(denied)?;
        web.services
            .open_flow_phone(context.binding, &sealed)
            .await?
    } else if let Ok(phone) = normalize_phone(&form.phone) {
        phone
    } else {
        view.operation.clone_from(&form.operation);
        return view.error(StatusCode::UNPROCESSABLE_ENTITY, "invalid-number");
    };
    if is_resend {
        view.sealed_phone.clone_from(&form.sealed_phone);
    } else {
        let sealed = web
            .services
            .seal_flow_phone(context.binding, &phone)
            .await?;
        view.sealed_phone = hex(sealed.expose());
    }
    let result = web
        .services
        .request_otp()
        .execute(SendRequest {
            phone: phone.expose(),
            browser: context.binding,
            operation,
            network,
        })
        .await?;
    match result {
        SendResult::WaitUntil(until) => {
            view.retry_seconds = web.services.retry_seconds(until).await?;
            view.challenge.clone_from(&form.challenge);
            view.operation.clone_from(&form.operation);
            view.error(StatusCode::TOO_MANY_REQUESTS, "wait")
        }
        SendResult::Challenge {
            id,
            resend_at,
            step,
            ..
        } => {
            view.challenge = id.to_string();
            view.retry_seconds = web.services.retry_seconds(resend_at).await?;
            view.operation = web.operation().await?;
            match step {
                SendStep::EnterCode => Ok(view.render(StatusCode::OK)),
                SendStep::InFlight | SendStep::Uncertain => {
                    view.error(StatusCode::OK, "send-uncertain")
                }
                SendStep::RetryOrCancel => {
                    view.challenge.clear();
                    view.error(StatusCode::SERVICE_UNAVAILABLE, "send-failed")
                }
            }
        }
    }
}

async fn verify(
    State(web): State<IdentityWeb>,
    network: Option<Extension<TrustedNetwork>>,
    headers: HeaderMap,
    Form(form): Form<SignInForm>,
) -> Response {
    let Some(Extension(TrustedNetwork(network))) = network else {
        return StatusCode::FORBIDDEN.into_response();
    };
    verify_form(&web, network, &headers, &form)
        .await
        .unwrap_or_else(response_for)
}

async fn verify_form(
    web: &IdentityWeb,
    network: IpAddr,
    headers: &HeaderMap,
    form: &SignInForm,
) -> Result<Response, DomainError> {
    let context = web.check_form(headers, form).await?;
    let challenge: UserChallengeId = form.challenge.parse().map_err(|_| denied())?;
    let nonce = operation_key(&form.operation)?;
    let operation = web
        .services
        .verification_key(context.binding, challenge, nonce, &form.code)
        .await?;
    let phone = web
        .services
        .open_flow_phone(
            context.binding,
            &EncryptedPhone::from_envelope(decode_hex(&form.sealed_phone, 256).ok_or_else(denied)?),
        )
        .await?;
    let result = web
        .services
        .verify_otp()
        .execute(VerifyInput {
            phone: phone.expose(),
            code: &form.code,
            browser: context.binding,
            network,
            challenge,
            operation,
            origin: &context.reference,
        })
        .await?;
    if let VerifyResult::Authenticated {
        account,
        bearer,
        origin,
        ..
    } = result
    {
        let (intent, effect) = origin.resume();
        let path = web
            .destinations
            .resume_path(account, intent, effect)
            .filter(|path| internal_path(path))
            .unwrap_or(ACCOUNT);
        let flow = web.services.browser_nonce().await?;
        let mut response = navigate(path, is_hx(headers));
        set_cookie(&mut response, SESSION, &hex(bearer.expose()))?;
        set_cookie(&mut response, FLOW, &hex(flow.expose()))?;
        set_cookie(
            &mut response,
            RESUME,
            &format!("{}.{}", form.tab, form.origin),
        )?;
        return Ok(response);
    }
    let mut view = SignInView::from_form(web, headers, &context).await?;
    view.challenge.clone_from(&form.challenge);
    view.sealed_phone.clone_from(&form.sealed_phone);
    view.operation = web.operation().await?;
    match result {
        VerifyResult::WrongCode => view.error(StatusCode::UNPROCESSABLE_ENTITY, "wrong-code"),
        VerifyResult::Expired => view.error(StatusCode::GONE, "expired-code"),
        VerifyResult::Exhausted => view.error(StatusCode::TOO_MANY_REQUESTS, "attempts-exhausted"),
        VerifyResult::Throttled { until } => {
            view.retry_seconds = web.services.retry_seconds(until).await?;
            view.error(StatusCode::TOO_MANY_REQUESTS, "wait")
        }
        _ => view.error(StatusCode::GONE, "restart"),
    }
}

async fn cancel(
    State(web): State<IdentityWeb>,
    headers: HeaderMap,
    Form(form): Form<SignInForm>,
) -> Response {
    let result = async {
        let context = web.check_form(&headers, &form).await?;
        let previous = web
            .services
            .origins()
            .cancel(context.binding, &context.reference)
            .await?;
        Ok(web.destinations.cancelled(&previous, is_hx(&headers)))
    }
    .await;
    result.unwrap_or_else(response_for)
}

pub(super) fn denied() -> DomainError {
    DomainError::unauthorised(ErrorCode::AuthenticationRequired)
}
pub(super) fn unavailable() -> Response {
    StatusCode::SERVICE_UNAVAILABLE.into_response()
}
fn response_for(error: DomainError) -> Response {
    if error.code() == ErrorCode::AuthenticationRequired {
        StatusCode::FORBIDDEN.into_response()
    } else {
        unavailable()
    }
}

pub(super) fn navigate(path: &'static str, hx: bool) -> Response {
    if hx {
        (StatusCode::OK, [("HX-Redirect", path)]).into_response()
    } else {
        (StatusCode::SEE_OTHER, [(header::LOCATION, path)]).into_response()
    }
}

fn internal_path(path: &str) -> bool {
    path.starts_with('/') && !path.starts_with("//") && !path.contains(['\\', '\r', '\n'])
}

pub(super) fn is_hx(headers: &HeaderMap) -> bool {
    headers.get("HX-Request").is_some_and(|v| v == "true")
}

fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut matches = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|line| line.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .filter_map(|(key, value)| (key == name).then_some(value));
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

pub(super) fn bearer_cookie(headers: &HeaderMap, name: &str) -> Option<Bearer> {
    parse_bearer(cookie(headers, name)?)
}
pub(super) fn parse_bearer(value: &str) -> Option<Bearer> {
    Some(Bearer::from_bytes(decode_hex(value, 32)?.try_into().ok()?))
}
fn signed(value: &str) -> Option<SignedOrigin> {
    decode_hex(value, 256).map(SignedOrigin::from_envelope)
}
pub(super) fn operation_key(value: &str) -> Result<OperationKey, DomainError> {
    Ok(OperationKey::new(
        *parse_bearer(value).ok_or_else(denied)?.expose(),
    ))
}

pub(super) fn set_cookie(
    response: &mut Response,
    name: &str,
    value: &str,
) -> Result<(), DomainError> {
    let mut cookie = HeaderValue::from_str(&format!(
        "{name}={value}; Path=/; Secure; HttpOnly; SameSite=Lax"
    ))
    .map_err(|_| denied())?;
    cookie.set_sensitive(true);
    response.headers_mut().append(header::SET_COOKIE, cookie);
    Ok(())
}

pub(super) fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(char::from(HEX[usize::from(byte >> 4)]));
        output.push(char::from(HEX[usize::from(byte & 15)]));
    }
    output
}

pub(super) fn decode_hex(value: &str, limit: usize) -> Option<Vec<u8>> {
    if value.len() > limit * 2 || !value.len().is_multiple_of(2) {
        return None;
    }
    value
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            u8::try_from(char::from(pair[0]).to_digit(16)? * 16 + char::from(pair[1]).to_digit(16)?)
                .ok()
        })
        .collect()
}

pub(super) fn language(locale: Locale) -> (&'static str, &'static str) {
    match locale {
        Locale::Fa => ("fa", "rtl"),
        Locale::En => ("en", "ltr"),
    }
}

#[derive(Template)]
#[template(path = "identity/signin.html")]
struct SignInView<'a> {
    web: &'a IdentityWeb,
    hx: bool,
    lang: &'static str,
    dir: &'static str,
    theme: &'static str,
    csrf: String,
    tab: String,
    origin: String,
    sealed_phone: String,
    operation: String,
    challenge: String,
    error_id: &'static str,
    error_message: String,
    retry_seconds: i64,
    title: String,
    phone_label: String,
    code_label: String,
    send_label: String,
    resend_label: String,
    verify_label: String,
    cancel_label: String,
    retry_label: String,
}

impl<'a> SignInView<'a> {
    async fn new(
        web: &'a IdentityWeb,
        headers: &HeaderMap,
        flow: &Bearer,
        tab: &Bearer,
        reference: &SignedOrigin,
    ) -> Result<Self, DomainError> {
        let text = |key| {
            web.catalog
                .format(web.locale, key, &[])
                .map_err(|_| DomainError::unavailable(ErrorCode::PrerequisiteUnavailable))
        };
        let (lang, dir) = language(web.locale);
        Ok(Self {
            web,
            hx: is_hx(headers),
            lang,
            dir,
            theme: kernel::locale::Theme::default().as_str(),
            csrf: web.csrf_token(flow).await?,
            tab: hex(tab.expose()),
            origin: hex(reference.expose()),
            sealed_phone: String::new(),
            operation: String::new(),
            challenge: String::new(),
            error_id: "",
            error_message: String::new(),
            retry_seconds: 0,
            title: text("identity-signin")?,
            phone_label: text("identity-phone")?,
            code_label: text("identity-code")?,
            send_label: text("identity-send")?,
            resend_label: text("identity-resend")?,
            verify_label: text("identity-verify")?,
            cancel_label: text("identity-cancel")?,
            retry_label: text("identity-retry")?,
        })
    }

    async fn from_form(
        web: &'a IdentityWeb,
        headers: &HeaderMap,
        context: &FormContext,
    ) -> Result<Self, DomainError> {
        Self::new(
            web,
            headers,
            &context.flow,
            &context.tab,
            &context.reference,
        )
        .await
    }

    fn error(mut self, status: StatusCode, id: &'static str) -> Result<Response, DomainError> {
        self.error_id = id;
        self.error_message = self
            .web
            .catalog
            .format(self.web.locale, &format!("identity-error-{id}"), &[])
            .map_err(|_| DomainError::unavailable(ErrorCode::PrerequisiteUnavailable))?;
        Ok(self.render(status))
    }

    fn render(&self, status: StatusCode) -> Response {
        Template::render(self).map_or_else(
            |_| unavailable(),
            |body| (status, [("X-Tankhor-Identity-Panel", "1")], Html(body)).into_response(),
        )
    }
}
