use std::{net::IpAddr, sync::Arc};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, Method, Request, StatusCode, header},
    response::Response,
};
use identity::{
    application::services::IdentityServices,
    domain::otp::OtpPolicy,
    ports::{RatePolicy, SubmissionOutcome},
};
use kernel::locale::Locale;
use scraper::{Html, Selector};
use testkit::fakes::{
    clock::FixedClock,
    id_generator::SequenceIdGenerator,
    identity::{
        FakeAccountRepository, FakeAnalyticsRepository, FakeIdentityAuditRepository,
        FakeIdentityCrypto, FakeIdentitySmsSender, FakeOriginRepository, FakeOtpRepository,
        FakeRateLimiter, FakeSessionRepository,
    },
    store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;
use web::{
    i18n::ConsoleCatalog,
    identity::signin::{IdentityDestinations, IdentityWeb, TrustedNetwork},
    security::CsrfProtectionState,
};

pub const SITE: &str = "https://shop.example.test";
pub const PHONE: &str = "09120001001";

pub struct Fixture {
    pub web: IdentityWeb,
    #[allow(dead_code, reason = "used by the privacy integration driver")]
    pub services: IdentityServices,
    #[allow(dead_code, reason = "used by the privacy integration driver")]
    pub store: FakeStore,
    #[allow(
        dead_code,
        reason = "only time-sensitive sign-in cases advance the clock"
    )]
    pub clock: Arc<FixedClock>,
    pub primary: Arc<FakeIdentitySmsSender>,
    #[allow(dead_code, reason = "only the sign-in failover drivers script it")]
    pub secondary: Arc<FakeIdentitySmsSender>,
}

impl Fixture {
    pub fn new(
        destinations: Arc<dyn IdentityDestinations>,
        outcomes: &[SubmissionOutcome],
    ) -> Self {
        let store = FakeStore::new();
        let clock = Arc::new(FixedClock::new(OffsetDateTime::UNIX_EPOCH));
        let primary = Arc::new(FakeIdentitySmsSender::scripted(outcomes.iter().copied()));
        let secondary = Arc::new(FakeIdentitySmsSender::scripted(
            [SubmissionOutcome::Unavailable; 3],
        ));
        let rate = RatePolicy {
            phone_limit: 8.try_into().unwrap(),
            network_limit: 12.try_into().unwrap(),
            window: Duration::minutes(5),
        };
        let services = IdentityServices {
            uow: Arc::new(FakeUnitOfWork::new(store.clone())),
            accounts: Arc::new(FakeAccountRepository::new(store.clone())),
            otps: Arc::new(FakeOtpRepository::new(store.clone())),
            sessions: Arc::new(FakeSessionRepository::new(store.clone())),
            origins: Arc::new(FakeOriginRepository::new(store.clone())),
            rates: Arc::new(FakeRateLimiter::new(store.clone())),
            clock: clock.clone(),
            ids: Arc::new(SequenceIdGenerator::new(1)),
            crypto: Arc::new(FakeIdentityCrypto::default()),
            audit: Arc::new(FakeIdentityAuditRepository::new(store.clone())),
            analytics: Arc::new(FakeAnalyticsRepository::new(store.clone())),
            primary: primary.clone(),
            secondary: secondary.clone(),
            otp_policy: OtpPolicy::new(
                Duration::minutes(2),
                Duration::seconds(10),
                2.try_into().unwrap(),
                rate,
                rate,
            )
            .unwrap(),
            session_lifetime: Duration::days(1),
            origin_lifetime: Duration::minutes(15),
            proof_lifetime: Duration::minutes(10),
            approval_lifetime: Duration::hours(24),
        };
        let catalog = ConsoleCatalog::load_authoritative().unwrap();
        let csrf = CsrfProtectionState::new(
            SITE,
            ConsoleCatalog::load_authoritative().unwrap(),
            Locale::En,
        )
        .unwrap();
        let web = IdentityWeb::new(services.clone(), catalog, csrf, Locale::En, destinations);
        Self {
            web,
            services,
            store,
            clock,
            primary,
            secondary,
        }
    }

    pub fn latest_code(&self) -> String {
        let messages = self.primary.captured();
        let message = messages.last().unwrap();
        String::from_utf8(message.code.expose().to_vec()).unwrap()
    }
}

#[derive(Default)]
pub struct Browser(std::collections::BTreeMap<String, String>);

pub struct Page {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub html: String,
}

impl Browser {
    pub async fn request(
        &mut self,
        app: &Router,
        method: Method,
        path: &str,
        hx: bool,
        form: String,
    ) -> Page {
        self.request_with(app, method, path, hx, form, |_| {}).await
    }

    pub async fn request_with(
        &mut self,
        app: &Router,
        method: Method,
        path: &str,
        hx: bool,
        form: String,
        customize: impl FnOnce(&mut Request<Body>),
    ) -> Page {
        let mut request = Request::builder().method(method.clone()).uri(path);
        if !self.0.is_empty() {
            let cookies: Vec<_> = self
                .0
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect();
            request = request.header(header::COOKIE, cookies.join("; "));
        }
        if method == Method::POST {
            request = request
                .header(header::ORIGIN, SITE)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        }
        if hx {
            request = request.header("HX-Request", "true");
        }
        let mut request = request.body(Body::from(form)).unwrap();
        request
            .extensions_mut()
            .insert(TrustedNetwork(IpAddr::from([127, 0, 0, 1])));
        customize(&mut request);
        let response = app.clone().oneshot(request).await.unwrap();
        self.receive(response).await
    }

    async fn receive(&mut self, response: Response) -> Page {
        let (parts, body) = response.into_parts();
        for cookie in parts.headers.get_all(header::SET_COOKIE) {
            let cookie = cookie.to_str().unwrap();
            let (name, value) = cookie.split(';').next().unwrap().split_once('=').unwrap();
            if value.is_empty() {
                self.0.remove(name);
            } else {
                self.0.insert(name.to_owned(), value.to_owned());
            }
        }
        Page {
            status: parts.status,
            headers: parts.headers,
            html: String::from_utf8(to_bytes(body, 256 * 1024).await.unwrap().to_vec()).unwrap(),
        }
    }
}

impl Page {
    pub fn form(&self, action: &str, extra: &[(&str, &str)]) -> String {
        let doc = Html::parse_document(&self.html);
        let form = doc
            .select(&Selector::parse(&format!("form[action='{action}']")).unwrap())
            .next()
            .expect("expected form");
        let mut fields = std::collections::BTreeMap::new();
        for input in form.select(&Selector::parse("input[name]").unwrap()) {
            if let Some(value) = input.value().attr("value") {
                fields.insert(input.value().attr("name").unwrap(), value);
            }
        }
        fields.extend(extra.iter().copied());
        fields
            .into_iter()
            .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
            .collect::<Vec<_>>()
            .join("&")
    }
}

fn encode(value: &str) -> String {
    use std::fmt::Write;
    let mut result = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.') {
            result.push(char::from(byte));
        } else {
            write!(result, "%{byte:02X}").unwrap();
        }
    }
    result
}
