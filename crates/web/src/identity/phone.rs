//! Ordinary same-person phone change. Both purpose-bound OTPs are dispatched by the
//! identity service; only keyed digests and binding-sealed envelopes travel through the
//! browser, so plaintext numbers and codes never persist and no approval exists here.

use askama::Template;
use axum::{
    Extension, Form,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
};
use identity::{
    application::{
        change_phone::{ChangeInput, ChangeOutcome, ChangePhone},
        request_otp::{SendResult, SendStep},
        verify_change_otp::{ChangeVerifyInput, ChangeVerifyResult, VerifyChangeOtp},
    },
    domain::phone::normalize_phone,
    ports::{ChangeScope, EncryptedPhone, OperationKey, OtpBinding},
};
use serde::Deserialize;

use super::signin::{
    BROWSER, FLOW, IdentityWeb, SESSION, SIGN_IN, TrustedNetwork, bearer_cookie, decode_hex, hex,
    is_hx, language, navigate, operation_key, parse_bearer, sensitive, unavailable,
};

#[derive(Deserialize)]
pub(super) struct SendForm {
    #[serde(default, rename = "csrf_token")]
    _csrf: String,
    #[serde(default)]
    tab: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    old_operation: String,
    #[serde(default)]
    new_operation: String,
    #[serde(default)]
    old_challenge: String,
    #[serde(default)]
    old_sealed: String,
    #[serde(default)]
    new_challenge: String,
    #[serde(default)]
    new_sealed: String,
    #[serde(default)]
    phone: String,
}

#[derive(Deserialize)]
pub(super) struct ConfirmForm {
    #[serde(default, rename = "csrf_token")]
    _csrf: String,
    #[serde(default)]
    tab: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    old_challenge: String,
    #[serde(default)]
    old_sealed: String,
    #[serde(default)]
    new_challenge: String,
    #[serde(default)]
    new_sealed: String,
    #[serde(default)]
    old_code: String,
    #[serde(default)]
    new_code: String,
}

#[derive(Template)]
#[template(path = "identity/phone.html")]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one flag per template render slot"
)]
struct PhoneView {
    lang: &'static str,
    dir: &'static str,
    theme: &'static str,
    hx: bool,
    title: String,
    old_label: String,
    new_label: String,
    code_label: String,
    send_label: String,
    confirm_label: String,
    wait_label: String,
    done: String,
    csrf: String,
    tab: String,
    version: String,
    old_operation: String,
    new_operation: String,
    old_challenge: String,
    old_sealed: String,
    new_challenge: String,
    new_sealed: String,
    old_sent: bool,
    new_sent: bool,
    completed: bool,
    error_id: Option<&'static str>,
    error_message: Option<String>,
    retry_seconds: i64,
}

pub(super) async fn page(State(web): State<IdentityWeb>, headers: HeaderMap) -> Response {
    let hx = is_hx(&headers);
    let Some(bearer) = bearer_cookie(&headers, SESSION) else {
        return navigate(SIGN_IN, hx);
    };
    let Some(flow) = bearer_cookie(&headers, FLOW) else {
        return navigate(SIGN_IN, hx);
    };
    let context = match web.services.change_context(&bearer).await {
        Ok(Some(context)) => context,
        Ok(None) => return navigate(SIGN_IN, hx),
        Err(_) => return unavailable(),
    };
    let Some((csrf, tab, old_operation, new_operation)) = fresh_render_state(&web, &flow).await
    else {
        return unavailable();
    };
    render(
        &web,
        hx,
        context.locale,
        context.theme,
        PhoneState {
            csrf,
            tab,
            version: context.phone_version.to_string(),
            old_operation,
            new_operation,
            ..PhoneState::empty()
        },
        StatusCode::OK,
        None,
        0,
    )
}

pub(super) async fn send_old(
    State(web): State<IdentityWeb>,
    headers: HeaderMap,
    Extension(network): Extension<TrustedNetwork>,
    Form(form): Form<SendForm>,
) -> Response {
    send(&web, &headers, network.0, &form, true).await
}

pub(super) async fn send_new(
    State(web): State<IdentityWeb>,
    headers: HeaderMap,
    Extension(network): Extension<TrustedNetwork>,
    Form(form): Form<SendForm>,
) -> Response {
    send(&web, &headers, network.0, &form, false).await
}

#[allow(
    clippy::too_many_lines,
    reason = "one guarded send flow, no shared half-steps"
)]
async fn send(
    web: &IdentityWeb,
    headers: &HeaderMap,
    network: std::net::IpAddr,
    form: &SendForm,
    old_side: bool,
) -> Response {
    let hx = is_hx(headers);
    let (Some(bearer), Some(flow)) = (
        bearer_cookie(headers, SESSION),
        bearer_cookie(headers, FLOW),
    ) else {
        return navigate(SIGN_IN, hx);
    };
    let context = match web.services.change_context(&bearer).await {
        Ok(Some(context)) => context,
        Ok(None) => return navigate(SIGN_IN, hx),
        Err(_) => return unavailable(),
    };
    let (Some(browser), Some(tab)) = (bearer_cookie(headers, BROWSER), parse_bearer(&form.tab))
    else {
        return navigate(SIGN_IN, hx);
    };
    let Ok(binding) = web.services.browser_binding(&browser, &tab).await else {
        return unavailable();
    };
    let Ok(version) = form.version.parse::<u64>() else {
        return navigate(SIGN_IN, hx);
    };
    let operation_source = if old_side {
        &form.old_operation
    } else {
        &form.new_operation
    };
    let Ok(operation) = operation_key(operation_source) else {
        return unavailable();
    };
    let Ok(number) = normalize_phone(&form.phone) else {
        return repage(web, hx, &flow, &context, form, "invalid-number", 0).await;
    };
    // Both proofs of one change must carry the SAME scope: the flow binds the shared
    // browser+tab pairing, while `operation` only distinguishes the two sends.
    let scope = ChangeScope {
        account: context.account,
        phone_version: version,
        phone: context.phone,
        flow: OperationKey::new(*binding.as_bytes()),
    };
    let binding_side = if old_side {
        OtpBinding::OldPhone(scope)
    } else {
        OtpBinding::NewPhone(scope)
    };
    let request = web.services.request_otp();
    let dispatched = request
        .execute_change(identity::application::request_otp::ChangeSendRequest {
            phone: form.phone.as_str(),
            browser: binding,
            operation,
            network,
            binding: binding_side,
        })
        .await;
    let (challenge, wait_until) = match dispatched {
        Ok(SendResult::Challenge {
            id,
            step: SendStep::EnterCode | SendStep::Uncertain,
            ..
        }) => (Some(id.to_string()), None),
        Ok(SendResult::Challenge {
            step: SendStep::RetryOrCancel,
            resend_at,
            ..
        }) => (None, Some(resend_at)),
        Ok(SendResult::Challenge { .. }) => (None, None),
        Ok(SendResult::WaitUntil(until)) => (None, Some(until)),
        Err(_) => return unavailable(),
    };
    if let Some(until) = wait_until {
        let seconds = web.services.retry_seconds(until).await.unwrap_or(0);
        return repage(web, hx, &flow, &context, form, "wait", seconds).await;
    }
    let Ok(sealed) = web
        .services
        .seal_flow_phone(binding, &number)
        .await
        .map(|sealed| hex(sealed.expose()))
    else {
        return unavailable();
    };
    let Some(challenge) = challenge else {
        return repage(web, hx, &flow, &context, form, "wait", 0).await;
    };
    let mut next = state_from(form);
    if old_side {
        next.old_challenge = challenge;
        next.old_sealed = sealed;
    } else {
        next.new_challenge = challenge;
        next.new_sealed = sealed;
    }
    next.old_sent = !next.old_challenge.is_empty();
    next.new_sent = !next.new_challenge.is_empty();
    let Some((csrf, _kept_tab, old_operation, new_operation)) =
        fresh_render_state(web, &flow).await
    else {
        return unavailable();
    };
    if old_side {
        next.old_operation = old_operation;
        next.new_operation = fresh_nonce(web).await;
    } else {
        next.new_operation = new_operation;
    }
    // The tab (and its sealing binding) stays the submitted one until confirmation.
    let body_state = PhoneState { csrf, ..next };
    render(
        web,
        hx,
        context.locale,
        context.theme,
        body_state,
        StatusCode::OK,
        None,
        0,
    )
}

#[allow(
    clippy::too_many_lines,
    reason = "proof, verify and rebind run as one guarded sequence"
)]
pub(super) async fn confirm(
    State(web): State<IdentityWeb>,
    headers: HeaderMap,
    Extension(network): Extension<TrustedNetwork>,
    Form(form): Form<ConfirmForm>,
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
    let (Some(browser), Some(tab)) = (bearer_cookie(&headers, BROWSER), parse_bearer(&form.tab))
    else {
        return navigate(SIGN_IN, hx);
    };
    let Ok(binding) = web.services.browser_binding(&browser, &tab).await else {
        return unavailable();
    };
    let Ok(version) = form.version.parse::<u64>() else {
        return unavailable();
    };
    let (Some(old_challenge), Some(new_challenge)) = (
        form.old_challenge.parse().ok(),
        form.new_challenge.parse().ok(),
    ) else {
        return unavailable();
    };
    let opened = |sealed: &str| {
        decode_hex(sealed, 256)
            .map(EncryptedPhone::from_envelope)
            .map(|envelope| (binding, envelope))
    };
    let (Some((_, old_envelope)), Some((_, new_envelope))) =
        (opened(&form.old_sealed), opened(&form.new_sealed))
    else {
        return unavailable();
    };
    let (Ok(old_number), Ok(new_number)) = (
        web.services.open_flow_phone(binding, &old_envelope).await,
        web.services.open_flow_phone(binding, &new_envelope).await,
    ) else {
        return unavailable();
    };
    let verify = VerifyChangeOtp {
        uow: &*web.services.uow,
        otps: &*web.services.otps,
        rates: &*web.services.rates,
        clock: &*web.services.clock,
        crypto: &*web.services.crypto,
        rate: web.services.otp_policy.verify(),
        proof_lifetime: web.services.proof_lifetime,
    };
    let old_proof = match verify
        .execute(ChangeVerifyInput {
            phone: old_number.expose(),
            code: &form.old_code,
            browser: binding,
            network: network.0,
            challenge: old_challenge,
        })
        .await
    {
        Ok(ChangeVerifyResult::Recorded { proof, .. }) => proof,
        Ok(_) => {
            return reconfirm(&web, hx, &flow, &context, &form, "invalid-code").await;
        }
        Err(_) => return unavailable(),
    };
    let new_proof = match verify
        .execute(ChangeVerifyInput {
            phone: new_number.expose(),
            code: &form.new_code,
            browser: binding,
            network: network.0,
            challenge: new_challenge,
        })
        .await
    {
        Ok(ChangeVerifyResult::Recorded { proof, .. }) => proof,
        Ok(_) => {
            return reconfirm(&web, hx, &flow, &context, &form, "invalid-code").await;
        }
        Err(_) => return unavailable(),
    };
    let change = ChangePhone {
        uow: &*web.services.uow,
        accounts: &*web.services.accounts,
        sessions: &*web.services.sessions,
        otps: &*web.services.otps,
        clock: &*web.services.clock,
        crypto: &*web.services.crypto,
    };
    match change
        .execute(ChangeInput {
            bearer: &bearer,
            expected_phone_version: version,
            old_proof,
            old_challenge,
            new_proof,
            new_challenge,
            replacement: new_number.expose(),
        })
        .await
    {
        Ok(ChangeOutcome::Changed { .. }) => {
            let state = PhoneState {
                csrf: fresh_csrf(&web, &flow).await,
                tab: form.tab.clone(),
                version: form.version.clone(),
                old_challenge: form.old_challenge.clone(),
                old_sealed: form.old_sealed.clone(),
                new_challenge: form.new_challenge.clone(),
                new_sealed: form.new_sealed.clone(),
                completed: true,
                ..PhoneState::send_sides()
            };
            render(
                &web,
                hx,
                context.locale,
                context.theme,
                state,
                StatusCode::OK,
                None,
                0,
            )
        }
        Ok(ChangeOutcome::InvalidProof) => {
            reconfirm(&web, hx, &flow, &context, &form, "invalid-code").await
        }
        Ok(ChangeOutcome::Conflict) => {
            reconfirm(&web, hx, &flow, &context, &form, "number-taken").await
        }
        Err(_) => unavailable(),
    }
}

async fn reconfirm(
    web: &IdentityWeb,
    hx: bool,
    flow: &identity::ports::Bearer,
    context: &identity::application::services::ChangeContext,
    form: &ConfirmForm,
    error: &'static str,
) -> Response {
    let state = PhoneState {
        csrf: fresh_csrf(web, flow).await,
        tab: form.tab.clone(),
        version: form.version.clone(),
        old_challenge: form.old_challenge.clone(),
        old_sealed: form.old_sealed.clone(),
        new_challenge: form.new_challenge.clone(),
        new_sealed: form.new_sealed.clone(),
        new_sent: true,
        old_sent: true,
        ..PhoneState::send_sides()
    };
    render(
        web,
        hx,
        context.locale,
        context.theme,
        state,
        StatusCode::UNPROCESSABLE_ENTITY,
        Some(error),
        0,
    )
}

async fn repage(
    web: &IdentityWeb,
    hx: bool,
    flow: &identity::ports::Bearer,
    context: &identity::application::services::ChangeContext,
    form: &SendForm,
    error: &'static str,
    retry_seconds: i64,
) -> Response {
    let mut state = state_from(form);
    state.csrf = fresh_csrf(web, flow).await;
    render(
        web,
        hx,
        context.locale,
        context.theme,
        state,
        if error == "wait" {
            StatusCode::TOO_MANY_REQUESTS
        } else {
            StatusCode::UNPROCESSABLE_ENTITY
        },
        Some(error),
        retry_seconds,
    )
}

#[derive(Clone)]
struct PhoneState {
    csrf: String,
    tab: String,
    version: String,
    old_operation: String,
    new_operation: String,
    old_challenge: String,
    old_sealed: String,
    new_challenge: String,
    new_sealed: String,
    old_sent: bool,
    new_sent: bool,
    completed: bool,
}

impl PhoneState {
    fn empty() -> Self {
        Self {
            csrf: String::new(),
            tab: String::new(),
            version: String::new(),
            old_operation: String::new(),
            new_operation: String::new(),
            old_challenge: String::new(),
            old_sealed: String::new(),
            new_challenge: String::new(),
            new_sealed: String::new(),
            old_sent: false,
            new_sent: false,
            completed: false,
        }
    }

    fn send_sides() -> Self {
        Self {
            old_sent: true,
            new_sent: true,
            ..Self::empty()
        }
    }
}

fn state_from(form: &SendForm) -> PhoneState {
    PhoneState {
        csrf: String::new(),
        tab: form.tab.clone(),
        version: form.version.clone(),
        old_operation: form.old_operation.clone(),
        new_operation: form.new_operation.clone(),
        old_challenge: form.old_challenge.clone(),
        old_sealed: form.old_sealed.clone(),
        new_challenge: form.new_challenge.clone(),
        new_sealed: form.new_sealed.clone(),
        old_sent: !form.old_challenge.is_empty(),
        new_sent: !form.new_challenge.is_empty(),
        completed: false,
    }
}

async fn fresh_nonce(web: &IdentityWeb) -> String {
    web.services
        .browser_nonce()
        .await
        .map(|nonce| hex(nonce.expose()))
        .unwrap_or_default()
}

async fn fresh_csrf(web: &IdentityWeb, flow: &identity::ports::Bearer) -> String {
    web.csrf_token(flow).await.unwrap_or_default()
}

async fn fresh_render_state(
    web: &IdentityWeb,
    flow: &identity::ports::Bearer,
) -> Option<(String, String, String, String)> {
    let csrf = web.csrf_token(flow).await.ok()?;
    Some((
        csrf,
        fresh_nonce(web).await,
        fresh_nonce(web).await,
        fresh_nonce(web).await,
    ))
}

#[allow(clippy::too_many_arguments, reason = "every value is one render slot")]
fn render(
    web: &IdentityWeb,
    hx: bool,
    locale: kernel::locale::Locale,
    theme: kernel::locale::Theme,
    state: PhoneState,
    status: StatusCode,
    error_id: Option<&'static str>,
    retry_seconds: i64,
) -> Response {
    let label = |key: &str| web.catalog.format(locale, key, &[]).unwrap_or_default();
    let (lang, dir) = language(locale);
    let view = PhoneView {
        lang,
        dir,
        theme: theme.as_str(),
        hx,
        title: label("identity-phone-title"),
        old_label: label("identity-phone-old"),
        new_label: label("identity-phone-new"),
        code_label: label("identity-phone-code"),
        send_label: label("identity-phone-send"),
        confirm_label: label("identity-phone-confirm"),
        wait_label: label("identity-phone-wait"),
        done: label("identity-phone-done"),
        csrf: state.csrf,
        tab: state.tab,
        version: state.version,
        old_operation: state.old_operation,
        new_operation: state.new_operation,
        old_challenge: state.old_challenge,
        old_sealed: state.old_sealed,
        new_challenge: state.new_challenge,
        new_sealed: state.new_sealed,
        old_sent: state.old_sent,
        new_sent: state.new_sent,
        completed: state.completed,
        error_id,
        error_message: error_id.map(|id| label(&format!("identity-error-{id}"))),
        retry_seconds,
    };
    let Ok(body) = view.render() else {
        return unavailable();
    };
    sensitive((status, [("X-Tankhor-Identity-Panel", "1")], Html(body)).into_response())
}
