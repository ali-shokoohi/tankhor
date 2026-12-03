//! Lost-number support: a claimant proves the replacement number and receives a case
//! reference; a second-factor-authenticated Console admin alone records the reviewed
//! approval; only `AssistedChange` then moves the number, consuming both one-use records.
//! No claimant response ever carries the end-user session cookie.

use std::sync::Arc;

use askama::Template;
use axum::{
    Extension, Form, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use identity::{
    application::{
        approve_lost_number::{ApprovalInput, ApprovalOutcome, ApproveLostNumber},
        change_phone::{AssistedChange, AssistedInput},
        request_otp::{ChangeSendRequest, SendResult, SendStep},
        services::IdentityServices,
        verify_change_otp::{ChangeVerifyInput, ChangeVerifyResult, VerifyChangeOtp},
    },
    domain::phone::normalize_phone,
    ports::{
        BindingDigest, ChangeProofId, ChangeScope, EncryptedPhone, OperationKey, OtpBinding,
        ReviewReason, ReviewedApprovalId,
    },
};
use kernel::{
    ids::{AccountId, UserChallengeId},
    locale::{Locale, Theme},
};
use serde::Deserialize;

use super::signin::{
    BROWSER, FLOW, IdentityWeb, SESSION, SIGN_IN, TrustedNetwork, bearer_cookie, decode_hex, hex,
    is_hx, language, navigate, operation_key, parse_bearer, sensitive, set_cookie, unavailable,
};
use crate::filters;
use crate::{
    console::{ConsoleServices, changes::extract_session_digest},
    i18n::ConsoleCatalog,
    security::{CookieSecurityPolicy, CsrfContext, CsrfProtectionState, enforce_csrf_middleware},
};

/// One bounded 32-byte hex field (proof ids, approval ids, case and operation keys).
fn bytes32(value: &str) -> Option<[u8; 32]> {
    decode_hex(value, 32).and_then(|raw| raw.try_into().ok())
}

#[derive(Deserialize)]
pub(super) struct RequestForm {
    #[serde(default, rename = "csrf_token")]
    _csrf: String,
    tab: String,
    phone: String,
    new_phone: String,
}

#[derive(Deserialize)]
pub(super) struct VerifyForm {
    #[serde(default, rename = "csrf_token")]
    _csrf: String,
    tab: String,
    case: String,
    account: String,
    version: String,
    challenge: String,
    sealed: String,
    code: String,
}

#[derive(Deserialize)]
pub(super) struct CompleteForm {
    #[serde(default, rename = "csrf_token")]
    _csrf: String,
    tab: String,
    case: String,
    version: String,
    challenge: String,
    sealed: String,
    proof: String,
}

#[derive(Template)]
#[template(path = "identity/support.html")]
struct SupportView {
    lang: &'static str,
    dir: &'static str,
    theme: &'static str,
    hx: bool,
    title: String,
    heading: String,
    direction: String,
    old_label: String,
    new_label: String,
    code_label: String,
    request_label: String,
    verify_label: String,
    complete_label: String,
    case_label: String,
    done: String,
    stage: &'static str,
    csrf: String,
    tab: String,
    case: String,
    account: String,
    version: String,
    challenge: String,
    sealed: String,
    proof: String,
    error_id: Option<&'static str>,
    error_message: Option<String>,
}

#[allow(clippy::too_many_arguments, reason = "every value is one render slot")]
fn render(
    web: &IdentityWeb,
    hx: bool,
    locale: Locale,
    theme: Theme,
    stage: &'static str,
    slots: (&str, &str, &str, &str, &str, &str, &str, &str),
    status: StatusCode,
    error: Option<&'static str>,
) -> Response {
    let label = |key: &str| web.catalog.format(locale, key, &[]).unwrap_or_default();
    let (lang, dir) = language(locale);
    let view = SupportView {
        lang,
        dir,
        theme: theme.as_str(),
        hx,
        title: label("identity-support-title"),
        heading: label("identity-support-heading"),
        direction: label("identity-support-direction"),
        old_label: label("identity-support-old"),
        new_label: label("identity-support-new"),
        code_label: label("identity-support-code"),
        request_label: label("identity-support-request"),
        verify_label: label("identity-support-verify"),
        complete_label: label("identity-support-complete"),
        case_label: label("identity-support-case"),
        done: label("identity-support-done"),
        stage,
        csrf: slots.0.to_owned(),
        tab: slots.1.to_owned(),
        case: slots.2.to_owned(),
        account: slots.3.to_owned(),
        version: slots.4.to_owned(),
        challenge: slots.5.to_owned(),
        sealed: slots.6.to_owned(),
        proof: slots.7.to_owned(),
        error_id: error,
        error_message: error.map(|id| label(&format!("identity-error-{id}"))),
    };
    sensitive(match view.render() {
        Ok(body) => (status, [("X-Tankhor-Identity-Panel", "1")], Html(body)).into_response(),
        Err(_) => unavailable(),
    })
}

async fn claimant_binding(
    web: &IdentityWeb,
    headers: &HeaderMap,
    tab_hex: &str,
) -> Option<BindingDigest> {
    let browser = bearer_cookie(headers, BROWSER)?;
    let tab = parse_bearer(tab_hex)?;
    web.services.browser_binding(&browser, &tab).await.ok()
}

/// Panels render in the signed-in account's stored preferences; a claimant
/// without a session (a lost number) sees the deployment default, never a
/// guess about the account behind the claim.
async fn preferences(web: &IdentityWeb, headers: &HeaderMap) -> (Locale, Theme) {
    let default = (web.locale, Theme::default());
    let Some(bearer) = bearer_cookie(headers, SESSION) else {
        return default;
    };
    match web.services.change_context(&bearer).await {
        Ok(Some(context)) => (context.locale, context.theme),
        _ => default,
    }
}

pub(super) async fn direction(State(web): State<IdentityWeb>, headers: HeaderMap) -> Response {
    let hx = is_hx(&headers);
    let (Ok(browser), Ok(flow), Ok(tab)) = (
        web.cookie_or_issue(&headers, BROWSER).await,
        web.cookie_or_issue(&headers, FLOW).await,
        web.services.browser_nonce().await,
    ) else {
        return unavailable();
    };
    let Ok(csrf) = web.csrf_token(&flow).await else {
        return unavailable();
    };
    let (locale, theme) = preferences(&web, &headers).await;
    let mut response = render(
        &web,
        hx,
        locale,
        theme,
        "direction",
        (&csrf, &hex(tab.expose()), "", "", "", "", "", ""),
        StatusCode::OK,
        None,
    );
    for (name, value) in [(BROWSER, hex(browser.expose())), (FLOW, hex(flow.expose()))] {
        if set_cookie(&mut response, name, &value).is_err() {
            return unavailable();
        }
    }
    response
}

#[allow(
    clippy::too_many_lines,
    reason = "request ceremony runs as one guarded sequence"
)]
pub(super) async fn request(
    State(web): State<IdentityWeb>,
    headers: HeaderMap,
    Extension(network): Extension<TrustedNetwork>,
    Form(form): Form<RequestForm>,
) -> Response {
    let hx = is_hx(&headers);
    let (locale, theme) = preferences(&web, &headers).await;
    let Some(flow) = bearer_cookie(&headers, FLOW) else {
        return navigate(SIGN_IN, hx);
    };
    let Some(binding) = claimant_binding(&web, &headers, &form.tab).await else {
        return navigate(SIGN_IN, hx);
    };
    let Ok(csrf) = web.csrf_token(&flow).await else {
        return unavailable();
    };
    let state = (csrf.as_str(), form.tab.as_str());
    let Some((account, phone_version, _)) = web
        .services
        .support_context(&form.phone)
        .await
        .unwrap_or(None)
    else {
        return render(
            &web,
            hx,
            locale,
            theme,
            "direction",
            (state.0, state.1, "", "", "", "", "", ""),
            StatusCode::NOT_FOUND,
            Some("unknown-number"),
        );
    };
    let Ok(new_number) = normalize_phone(&form.new_phone) else {
        return render(
            &web,
            hx,
            locale,
            theme,
            "direction",
            (state.0, state.1, "", "", "", "", "", ""),
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("invalid-number"),
        );
    };
    let Ok(digest) = web.services.crypto.lookup_digest(&new_number).await else {
        return unavailable();
    };
    let Ok(case_source) = web.services.browser_nonce().await else {
        return unavailable();
    };
    let case = OperationKey::new(*case_source.expose());
    let scope = ChangeScope {
        account,
        phone_version,
        phone: digest,
        flow: case,
    };
    let result = web
        .services
        .request_otp()
        .execute_change(ChangeSendRequest {
            phone: &form.new_phone,
            browser: binding,
            operation: case,
            network: network.0,
            binding: OtpBinding::ReviewedReplacement { case, scope },
        })
        .await;
    let challenge = match result {
        Ok(SendResult::Challenge {
            id,
            step: SendStep::EnterCode | SendStep::Uncertain,
            ..
        }) => id,
        Ok(SendResult::Challenge { .. } | SendResult::WaitUntil(_)) => {
            return render(
                &web,
                hx,
                locale,
                theme,
                "direction",
                (state.0, state.1, "", "", "", "", "", ""),
                StatusCode::TOO_MANY_REQUESTS,
                Some("wait"),
            );
        }
        Err(_) => return unavailable(),
    };
    let Ok(sealed) = web.services.seal_flow_phone(binding, &new_number).await else {
        return unavailable();
    };
    render(
        &web,
        hx,
        locale,
        theme,
        "verify",
        (
            state.0,
            state.1,
            &hex(case.as_bytes()),
            &account.to_string(),
            &phone_version.to_string(),
            &challenge.to_string(),
            &hex(sealed.expose()),
            "",
        ),
        StatusCode::OK,
        None,
    )
}

async fn verify_otp(
    web: &IdentityWeb,
    binding: BindingDigest,
    network: std::net::IpAddr,
    phone: &str,
    code: &str,
    challenge: UserChallengeId,
) -> Result<identity::ports::ChangeProofId, ()> {
    let service = VerifyChangeOtp {
        uow: &*web.services.uow,
        otps: &*web.services.otps,
        rates: &*web.services.rates,
        clock: &*web.services.clock,
        crypto: &*web.services.crypto,
        rate: web.services.otp_policy.verify(),
        proof_lifetime: web.services.proof_lifetime,
    };
    match service
        .execute(ChangeVerifyInput {
            phone,
            code,
            browser: binding,
            network,
            challenge,
        })
        .await
    {
        Ok(ChangeVerifyResult::Recorded { proof, .. }) => Ok(proof),
        _ => Err(()),
    }
}

pub(super) async fn verify(
    State(web): State<IdentityWeb>,
    headers: HeaderMap,
    Extension(network): Extension<TrustedNetwork>,
    Form(form): Form<VerifyForm>,
) -> Response {
    let hx = is_hx(&headers);
    let (locale, theme) = preferences(&web, &headers).await;
    let Some(flow) = bearer_cookie(&headers, FLOW) else {
        return navigate(SIGN_IN, hx);
    };
    let Some(binding) = claimant_binding(&web, &headers, &form.tab).await else {
        return navigate(SIGN_IN, hx);
    };
    let Ok(csrf) = web.csrf_token(&flow).await else {
        return unavailable();
    };
    let card = (
        csrf.as_str(),
        form.tab.as_str(),
        form.case.as_str(),
        form.account.as_str(),
        form.version.as_str(),
        form.challenge.as_str(),
        form.sealed.as_str(),
    );
    let Some(challenge) = form.challenge.parse::<UserChallengeId>().ok() else {
        return unavailable();
    };
    let Some(sealed_raw) = decode_hex(&form.sealed, 256) else {
        return unavailable();
    };
    let Ok(number) = web
        .services
        .open_flow_phone(binding, &EncryptedPhone::from_envelope(sealed_raw))
        .await
    else {
        return unavailable();
    };
    let phone = number.expose().to_owned();
    match verify_otp(&web, binding, network.0, &phone, &form.code, challenge).await {
        Ok(proof) => render(
            &web,
            hx,
            locale,
            theme,
            "complete",
            (
                card.0,
                card.1,
                card.2,
                card.3,
                card.4,
                card.5,
                card.6,
                &hex(proof.as_bytes()),
            ),
            StatusCode::OK,
            None,
        ),
        Err(()) => render(
            &web,
            hx,
            locale,
            theme,
            "verify",
            (card.0, card.1, card.2, card.3, card.4, card.5, card.6, ""),
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("invalid-code"),
        ),
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "completion ceremony runs as one guarded sequence"
)]
pub(super) async fn complete(
    State(web): State<IdentityWeb>,
    headers: HeaderMap,
    Form(form): Form<CompleteForm>,
) -> Response {
    let hx = is_hx(&headers);
    let (locale, theme) = preferences(&web, &headers).await;
    let Some(flow) = bearer_cookie(&headers, FLOW) else {
        return navigate(SIGN_IN, hx);
    };
    let Some(binding) = claimant_binding(&web, &headers, &form.tab).await else {
        return navigate(SIGN_IN, hx);
    };
    let Ok(csrf) = web.csrf_token(&flow).await else {
        return unavailable();
    };
    let (Ok(challenge), Some(proof_raw), Some(sealed_raw), Ok(version)) = (
        form.challenge.parse::<UserChallengeId>(),
        bytes32(&form.proof),
        decode_hex(&form.sealed, 256),
        form.version.parse::<u64>(),
    ) else {
        return unavailable();
    };
    let Ok(number) = web
        .services
        .open_flow_phone(binding, &EncryptedPhone::from_envelope(sealed_raw))
        .await
    else {
        return unavailable();
    };
    let proof = ChangeProofId::new(proof_raw);
    let service = AssistedChange {
        uow: &*web.services.uow,
        accounts: &*web.services.accounts,
        otps: &*web.services.otps,
        crypto: &*web.services.crypto,
        audit: &*web.services.audit,
        clock: &*web.services.clock,
    };
    let outcome = service
        .execute(AssistedInput {
            approval: ReviewedApprovalId::new(*proof.as_bytes()),
            proof,
            proof_challenge: challenge,
            expected_phone_version: version,
            replacement: number.expose(),
        })
        .await;
    match outcome {
        Ok(identity::application::change_phone::ChangeOutcome::Changed { .. }) => render(
            &web,
            hx,
            locale,
            theme,
            "done",
            (
                &csrf,
                &form.tab,
                &form.case,
                "",
                &form.version,
                &form.challenge,
                &form.sealed,
                &form.proof,
            ),
            StatusCode::OK,
            None,
        ),
        Ok(identity::application::change_phone::ChangeOutcome::InvalidProof) => render(
            &web,
            hx,
            locale,
            theme,
            "complete",
            (
                &csrf,
                &form.tab,
                &form.case,
                "",
                &form.version,
                &form.challenge,
                &form.sealed,
                &form.proof,
            ),
            StatusCode::CONFLICT,
            Some("review-pending"),
        ),
        Ok(identity::application::change_phone::ChangeOutcome::Conflict) => render(
            &web,
            hx,
            locale,
            theme,
            "complete",
            (
                &csrf,
                &form.tab,
                &form.case,
                "",
                &form.version,
                &form.challenge,
                &form.sealed,
                &form.proof,
            ),
            StatusCode::CONFLICT,
            Some("number-taken"),
        ),
        Err(_) => unavailable(),
    }
}

#[derive(Deserialize)]
pub(super) struct ReviewForm {
    #[serde(default, rename = "csrf_token")]
    _csrf: String,
    case: String,
    account: String,
    version: String,
    reason: String,
    replacement: String,
    proof: String,
    challenge: String,
}

#[derive(Template)]
#[template(path = "console/support_review.html")]
struct ReviewView {
    lang: &'static str,
    dir: &'static str,
    theme: &'static str,
    title: String,
    heading: String,
    case_label: String,
    account_label: String,
    version_label: String,
    reason_label: String,
    lost: String,
    recycled: String,
    replacement_label: String,
    proof_label: String,
    challenge_label: String,
    submit: String,
    approved_label: String,
    csrf: String,
    approval: String,
    error_id: Option<&'static str>,
    error_message: Option<String>,
}

fn token_of(csrf: Option<&Extension<CsrfContext>>) -> String {
    csrf.map_or_else(String::new, |Extension(context)| {
        String::from_utf8(context.expected_bytes().to_vec()).unwrap_or_default()
    })
}

fn render_review(
    state: &SupportOperatorState,
    csrf: String,
    approval: String,
    status: StatusCode,
    error: Option<&'static str>,
) -> Response {
    let label = |key: &str| {
        state
            .catalog
            .format(Locale::Fa, key, &[])
            .unwrap_or_default()
    };
    let view = ReviewView {
        lang: "fa",
        dir: "rtl",
        theme: "system",
        title: label("identity-review-title"),
        heading: label("identity-review-title"),
        case_label: label("identity-review-case"),
        account_label: label("identity-review-account"),
        version_label: label("identity-review-version"),
        reason_label: label("identity-review-reason"),
        lost: label("identity-review-lost"),
        recycled: label("identity-review-recycled"),
        replacement_label: label("identity-review-replacement"),
        proof_label: label("identity-review-proof"),
        challenge_label: label("identity-review-challenge"),
        submit: label("identity-review-submit"),
        approved_label: label("identity-review-approved"),
        csrf,
        approval,
        error_id: error,
        error_message: error.map(|id| label(&format!("identity-error-{id}"))),
    };
    match view.render() {
        Ok(body) => (status, Html(body)).into_response(),
        Err(_) => unavailable(),
    }
}

pub(super) async fn review_page(
    State(state): State<SupportOperatorState>,
    headers: HeaderMap,
    csrf: Option<Extension<CsrfContext>>,
) -> Response {
    if extract_session_digest(&state.services, state.cookies, &headers)
        .await
        .is_none()
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    render_review(
        &state,
        token_of(csrf.as_ref()),
        String::new(),
        StatusCode::OK,
        None,
    )
}

pub(super) async fn review(
    State(state): State<SupportOperatorState>,
    headers: HeaderMap,
    csrf: Option<Extension<CsrfContext>>,
    Form(form): Form<ReviewForm>,
) -> Response {
    let Some(actor) = extract_session_digest(&state.services, state.cookies, &headers).await else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let (Ok(case), Ok(account), Ok(version), Some(proof_raw), Ok(challenge)) = (
        operation_key(&form.case),
        form.account.parse::<AccountId>(),
        form.version.parse::<u64>(),
        bytes32(&form.proof),
        form.challenge.parse::<UserChallengeId>(),
    ) else {
        return render_review(
            &state,
            token_of(csrf.as_ref()),
            String::new(),
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("invalid-review"),
        );
    };
    let reason = match form.reason.as_str() {
        "lost_number" => ReviewReason::LostNumber,
        "recycled_number" => ReviewReason::RecycledNumber,
        _ => {
            return render_review(
                &state,
                token_of(csrf.as_ref()),
                String::new(),
                StatusCode::UNPROCESSABLE_ENTITY,
                Some("invalid-review"),
            );
        }
    };
    let service = ApproveLostNumber {
        uow: &*state.services.uow,
        sessions: &*state.services.sessions,
        admins: &*state.services.admins,
        accounts: &*state.identity.accounts,
        otps: &*state.identity.otps,
        crypto: &*state.identity.crypto,
        clock: &*state.services.clock,
        approval_lifetime: state.identity.approval_lifetime,
    };
    match service
        .execute(ApprovalInput {
            actor,
            case,
            reason: Some(reason),
            account,
            expected_phone_version: version,
            replacement: &form.replacement,
            proof: ChangeProofId::new(proof_raw),
            proof_challenge: challenge,
        })
        .await
    {
        Ok(ApprovalOutcome::Approved { approval }) => render_review(
            &state,
            token_of(csrf.as_ref()),
            hex(approval.as_bytes()),
            StatusCode::OK,
            None,
        ),
        Ok(ApprovalOutcome::Refused) => render_review(
            &state,
            token_of(csrf.as_ref()),
            String::new(),
            StatusCode::FORBIDDEN,
            Some("review-refused"),
        ),
        Err(_) => unavailable(),
    }
}

#[derive(Clone)]
pub struct SupportOperatorState {
    pub services: ConsoleServices,
    pub identity: IdentityServices,
    pub catalog: Arc<ConsoleCatalog>,
    pub cookies: CookieSecurityPolicy,
}

pub fn review_router(state: SupportOperatorState, csrf: CsrfProtectionState) -> Router {
    Router::new()
        .route(
            "/console/support/phone-change/review",
            get(review_page).post(review),
        )
        .route_layer(axum::middleware::from_fn_with_state(
            csrf,
            enforce_csrf_middleware,
        ))
        .with_state(state)
}
