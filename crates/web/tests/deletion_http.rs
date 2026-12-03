#[path = "support/identity.rs"]
mod identity_fixture;

use std::sync::Arc;

use admin::{
    domain::settings::{SettingKey, SettingValue},
    ports::settings_repository::{SettingRecord, SettingVersion},
};
use axum::{
    Extension, Router,
    http::{Method, StatusCode},
};
use identity::{
    application::{
        request_deletion::{
            Confirmation, Disclosure, DisclosureQuote, RequestDeletion, ReviewedDeletion,
        },
        services::IdentityServices,
    },
    ports::{Bearer, OperationKey, SubmissionOutcome::Accepted, Tokens},
};
use identity_fixture::{Browser, Fixture, PHONE};
use kernel::{error::DomainError, locale::Locale, ports::unit_of_work::TransactionMode};
use testkit::fakes::settings_repository::FakeSettingsRepository;
use time::{Duration, OffsetDateTime};
use web::identity::{
    privacy::{PrivacyDisclosure, PrivacyReview, PrivacyReviewProvider},
    signin::AccountDestinations,
};

const PRIVACY: &str = "/account/privacy";
const CONFIRM: &str = "/account/privacy/confirm";

// Both the quote and the reviewed terms stay in this per-test server fixture.
struct IsolatedDisclosure {
    services: IdentityServices,
    settings: FakeSettingsRepository,
    current: std::sync::atomic::AtomicU32,
    review: tokio::sync::Mutex<Option<ReviewedDeletion>>,
}

impl IsolatedDisclosure {
    fn service(&self) -> RequestDeletion<'_> {
        RequestDeletion {
            access: self.services.access(),
            settings: &self.settings,
            otps: &*self.services.otps,
            analytics: &*self.services.analytics,
            ids: &*self.services.ids,
            review_lifetime: Duration::minutes(5),
        }
    }

    async fn quote(&self, bearer: &Bearer) -> Result<Option<DisclosureQuote>, DomainError> {
        let amount = self.current.load(std::sync::atomic::Ordering::Relaxed);
        Ok(self
            .services
            .access()
            .execute(Some(bearer))
            .await?
            .map(|view| DisclosureQuote {
                account: view.account,
                amount: Tokens(u64::from(amount)),
                decision: OperationKey::new([amount.to_le_bytes()[0]; 32]),
            }))
    }

    async fn remember(&self, terms: ReviewedDeletion) -> PrivacyReview {
        let page = PrivacyReview {
            reference: "fixture-review".to_owned(),
            amount: terms.amount(),
            deadline: terms.deadline(),
        };
        *self.review.lock().await = Some(terms);
        page
    }
}

#[async_trait::async_trait]
impl PrivacyDisclosure for IsolatedDisclosure {
    async fn review(&self, bearer: &Bearer) -> Result<PrivacyReviewProvider, DomainError> {
        Ok(
            match self
                .service()
                .review(bearer, self.quote(bearer).await?)
                .await?
            {
                Disclosure::Reviewed(terms) => {
                    PrivacyReviewProvider::Reviewed(self.remember(terms).await)
                }
                Disclosure::Unavailable => PrivacyReviewProvider::Unavailable,
                Disclosure::Denied => PrivacyReviewProvider::Denied,
            },
        )
    }

    async fn confirm(
        &self,
        bearer: &Bearer,
        reference: &str,
    ) -> Result<PrivacyReviewProvider, DomainError> {
        let terms = self.review.lock().await.clone();
        let Some(terms) = terms.filter(|_| reference == "fixture-review") else {
            return Ok(PrivacyReviewProvider::Denied);
        };
        Ok(
            match self
                .service()
                .confirm(
                    bearer,
                    &terms,
                    self.quote(bearer).await?,
                    OperationKey::new([27; 32]),
                    true,
                )
                .await?
            {
                Confirmation::Confirmed(request) => PrivacyReviewProvider::Pending {
                    deadline: request.deadline,
                },
                Confirmation::ReviewAgain(terms) => {
                    PrivacyReviewProvider::ReviewAgain(self.remember(terms).await)
                }
                Confirmation::Unavailable => PrivacyReviewProvider::Unavailable,
                Confirmation::Denied | Confirmation::Cancelled => PrivacyReviewProvider::Denied,
            },
        )
    }
}

async fn sign_in(fixture: &Fixture, app: &Router) -> Browser {
    let mut browser = Browser::default();
    let page = browser
        .request(app, Method::GET, "/sign-in", false, String::new())
        .await;
    let send = "/sign-in/send";
    let page = browser
        .request(
            app,
            Method::POST,
            send,
            false,
            page.form(send, &[("phone", PHONE)]),
        )
        .await;
    let verify = "/sign-in/verify";
    let page = browser
        .request(
            app,
            Method::POST,
            verify,
            false,
            page.form(verify, &[("code", &fixture.latest_code())]),
        )
        .await;
    assert_eq!(page.status, StatusCode::SEE_OTHER);
    assert!(fixture.secondary.captured().is_empty());
    // The disclosure assertions below check the English catalog explicitly.
    let snapshot = fixture.store.try_read_committed().unwrap();
    let account = snapshot.identity.accounts.values().next().unwrap();
    let mut tx = fixture
        .services
        .uow
        .begin(TransactionMode::ReadWrite)
        .await
        .unwrap();
    let mut preferences = account.preferences;
    preferences.locale = Locale::En;
    fixture
        .services
        .accounts
        .update_preferences(&mut tx, account.id, account.version, preferences)
        .await
        .unwrap();
    fixture.services.uow.commit(tx).await.unwrap();
    browser
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "compares the same review through cancel, change and confirmation"
)]
async fn deletion_120_disclosure_cancel_and_confirm() {
    for hx in [false, true] {
        let fixture = Fixture::new(Arc::new(AccountDestinations), &[Accepted]);
        let key = SettingKey::AccountRecoveryDays;
        let setting = SettingVersion::new(
            "019a53a0-0000-7000-8000-000000000012".parse().unwrap(),
            key,
            SettingValue::Number(30),
            "019a53a0-0000-7000-8000-000000000013".parse().unwrap(),
            OffsetDateTime::UNIX_EPOCH,
        )
        .unwrap();
        fixture.store.seed(|s| {
            s.settings.insert(key, SettingRecord::new(setting));
        });
        let provider = Arc::new(IsolatedDisclosure {
            services: fixture.services.clone(),
            settings: FakeSettingsRepository::new(fixture.store.clone()),
            current: 120.into(),
            review: tokio::sync::Mutex::new(None),
        });
        let app = fixture
            .web
            .router()
            .layer(Extension(provider.clone() as Arc<dyn PrivacyDisclosure>));
        let mut browser = sign_in(&fixture, &app).await;
        let review = browser
            .request(&app, Method::GET, PRIVACY, hx, String::new())
            .await;
        assert_eq!(review.status, StatusCode::OK);
        assert_eq!(review.headers["cache-control"], "no-store");
        assert!(review.html.contains("120") && review.html.contains("1970-01-31"));
        assert!(
            review.html.to_lowercase().contains("forfeit")
                && review.html.to_lowercase().contains("no cash refund")
        );
        assert!(
            fixture
                .store
                .try_read_committed()
                .unwrap()
                .identity
                .pending
                .is_empty()
        );
        let cancel = browser
            .request(
                &app,
                Method::POST,
                CONFIRM,
                hx,
                review.form(CONFIRM, &[("intent", "cancel")]),
            )
            .await;
        assert_eq!(
            cancel.status,
            if hx {
                StatusCode::OK
            } else {
                StatusCode::SEE_OTHER
            }
        );
        assert!(
            fixture
                .store
                .try_read_committed()
                .unwrap()
                .identity
                .pending
                .is_empty()
        );
        let review = browser
            .request(&app, Method::GET, PRIVACY, hx, String::new())
            .await;
        provider
            .current
            .store(121, std::sync::atomic::Ordering::Relaxed);
        let changed = browser
            .request(
                &app,
                Method::POST,
                CONFIRM,
                hx,
                review.form(CONFIRM, &[("intent", "confirm")]),
            )
            .await;
        assert_eq!(changed.status, StatusCode::CONFLICT);
        assert!(changed.html.contains("121"));
        assert!(
            fixture
                .store
                .try_read_committed()
                .unwrap()
                .identity
                .pending
                .is_empty()
        );
        let accepted = browser
            .request(
                &app,
                Method::POST,
                CONFIRM,
                hx,
                changed.form(CONFIRM, &[("intent", "confirm")]),
            )
            .await;
        assert_eq!(accepted.status, StatusCode::OK);
        assert!(accepted.html.contains("1970-01-31"));
        assert!(!accepted.html.contains("settlement") && !accepted.html.contains("receipt"));
        let state = fixture.store.try_read_committed().unwrap().identity;
        let request = state.pending.values().next().unwrap();
        assert_eq!(request.disclosed, Tokens(121));
        assert_eq!(
            request.deadline,
            OffsetDateTime::UNIX_EPOCH + Duration::days(30)
        );
        assert!(
            state
                .sessions
                .values()
                .all(|session| session.revoked_at.is_some())
        );
    }
}

#[tokio::test]
async fn unavailable_disclosure_remains_read_only_and_has_retry() {
    let fixture = Fixture::new(Arc::new(AccountDestinations), &[Accepted]);
    let app = fixture.web.router();
    let mut browser = sign_in(&fixture, &app).await;
    for hx in [false, true] {
        let page = browser
            .request(&app, Method::GET, PRIVACY, hx, String::new())
            .await;
        assert_eq!(page.status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(page.html.contains("Retry") && !page.html.contains(CONFIRM));
        let account = browser
            .request(&app, Method::GET, "/account", hx, String::new())
            .await;
        let attempted = browser
            .request(
                &app,
                Method::POST,
                CONFIRM,
                hx,
                account.form(
                    "/account/sign-out",
                    &[
                        ("intent", "confirm"),
                        ("reference", "invented"),
                        ("amount", "120"),
                    ],
                ),
            )
            .await;
        assert_eq!(attempted.status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(
            fixture
                .store
                .try_read_committed()
                .unwrap()
                .identity
                .pending
                .is_empty()
        );
        let account = browser
            .request(&app, Method::GET, "/account", hx, String::new())
            .await;
        assert_eq!(account.status, StatusCode::OK);
    }
}
