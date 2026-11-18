//! T464 web acceptance: persisted Blocked publication explanations and rejected publish pages.

mod support;

use admin::{
    domain::{
        admin_state::{AdminState, Eligibility, SecurityEpoch},
        audit::AuditAction,
        change_approval::Approval,
        change_revision::{ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue},
        flag::FlagKey,
        flag_readiness::{CapabilityEvidence, ControlledCapabilityEvidence},
        publication::{PublicationBlockedReason, PublicationRequest, PublicationState},
    },
    ports::flag_repository::{FlagRecord, FlagVersion},
};
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
    response::Response,
};
use kernel::ids::{AdminId, ChangeId};
use scraper::{Html, Selector};
use support::{CSRF, Fixture, ORIGIN, seed_console_session};
use time::OffsetDateTime;
use tower::ServiceExt;
use web::{console::changes::changes_router, security::CookieSecurityPolicy};

const KEY: FlagKey = FlagKey::PartnerWidgetApi;
const APPROVAL: &str = "019a53a0-7500-7000-8000-000000000001";
const CHANGE: &str = "019a53a0-7300-7000-8000-000000000001";
const PASS: CapabilityEvidence = CapabilityEvidence::new(true, Some(true));

fn id<T: std::str::FromStr>(value: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    value.parse().unwrap()
}

fn app(fixture: &Fixture) -> axum::Router {
    changes_router(
        fixture.services.clone(),
        fixture.csrf(),
        CookieSecurityPolicy::loopback_insecure_dev(),
    )
}

fn cookie(session: &str) -> String {
    format!("tankhor_dev_admin_session={session}")
}

struct Seeded {
    fixture: Fixture,
    change: ChangeId,
    creator: AdminId,
    now: OffsetDateTime,
}

/// Seeds an OFF flag, an enable draft, and a reviewed+approved report built from `evidence`.
fn seeded(evidence: CapabilityEvidence) -> Seeded {
    let fixture = Fixture::new();
    let creator: AdminId = id("019a53a0-7100-7000-8000-000000000001");
    let reviewer: AdminId = id("019a53a0-7100-7000-8000-000000000002");
    let now = OffsetDateTime::from_unix_timestamp(1_767_225_600).unwrap();
    let baseline = id("019a53a0-7000-7000-8000-000000000001");
    let change: ChangeId = id(CHANGE);
    let draft = ChangeDraft::new(change, ChangeSubject::Flag(KEY), baseline, creator)
        .append_revision(
            ChangeRevision::new(
                id("019a53a0-7300-7000-8000-000000000002"),
                change,
                1,
                ChangeValue::Boolean(true),
                None,
                creator,
                now,
            ),
            None,
        )
        .unwrap();
    let controlled = ControlledCapabilityEvidence::new();
    controlled.set(KEY, evidence);
    let report = controlled
        .source()
        .snapshot()
        .fresh_report(
            id("019a53a0-7400-7000-8000-000000000001"),
            &draft,
            KEY,
            reviewer,
            now,
        )
        .unwrap();
    let approval = Approval::new(id(APPROVAL), reviewer, &report, now).unwrap();
    fixture.store.seed(|state| {
        for admin in [creator, reviewer] {
            state.admins.insert(
                admin,
                AdminState::new(admin, Eligibility::Active, SecurityEpoch::new(0)),
            );
        }
        let version = FlagVersion::new(baseline, KEY, false, creator, now);
        state.flags.insert(KEY, FlagRecord::new(version.clone()));
        state.flag_history.insert(KEY, vec![version]);
        state.changes.insert(change, draft);
        state.previews.insert(report.id(), report);
        state.approvals.insert(approval.id(), approval);
    });
    Seeded {
        fixture,
        change,
        creator,
        now,
    }
}

/// Persists a publication admitted under Ready evidence, then durably blocked with `reason`.
fn seed_blocked(seed: &Seeded, reason: PublicationBlockedReason) {
    let read = seed.fixture.store.try_read_committed().unwrap();
    let draft = read.changes.get(&seed.change).unwrap().clone();
    let scheduler = read.admins.get(&seed.creator).unwrap().clone();
    drop(read);
    let controlled = ControlledCapabilityEvidence::new();
    controlled.set(KEY, PASS);
    let report = controlled
        .source()
        .snapshot()
        .fresh_report(
            id("019a53a0-7400-7000-8000-000000000009"),
            &draft,
            KEY,
            id("019a53a0-7100-7000-8000-000000000002"),
            seed.now,
        )
        .unwrap();
    let approval = Approval::new(
        id("019a53a0-7500-7000-8000-000000000009"),
        id("019a53a0-7100-7000-8000-000000000002"),
        &report,
        seed.now,
    )
    .unwrap();
    let mut publication = PublicationRequest::new_immediate(
        id("019a53a0-7700-7000-8000-000000000001"),
        &scheduler,
        &draft,
        &approval,
        &report,
        draft.baseline_version(),
        seed.now,
        true,
    )
    .unwrap();
    publication.mark_blocked(reason).unwrap();
    seed.fixture.store.seed(|state| {
        state.previews.insert(report.id(), report);
        state.approvals.insert(approval.id(), approval);
        state.publications.insert(publication.id(), publication);
    });
}

fn move_head(seed: &Seeded) {
    seed.fixture.store.seed(|state| {
        let draft = state.changes.get(&seed.change).unwrap().clone();
        let head = draft.head();
        let revised = draft
            .append_revision(
                ChangeRevision::new(
                    id("019a53a0-7300-7000-8000-000000000003"),
                    seed.change,
                    2,
                    ChangeValue::Boolean(true),
                    None,
                    seed.creator,
                    seed.now,
                ),
                head,
            )
            .unwrap();
        state.changes.insert(seed.change, revised);
    });
}

async fn session(seed: &Seeded, n: u8) -> String {
    seed_console_session(
        &seed.fixture,
        seed.creator,
        id(&format!("019a53a0-7600-7000-8000-0000000000{n:02}")),
    )
    .await
}

async fn get(seed: &Seeded, session: &str, query: &str, htmx: bool) -> Response {
    let mut request = Request::builder()
        .method("GET")
        .uri(format!("/console/changes/{}{query}", seed.change))
        .header("cookie", cookie(session));
    if htmx {
        request = request.header("hx-request", "true");
    }
    app(&seed.fixture)
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn publish(seed: &Seeded, session: &str, query: &str, body: &str, htmx: bool) -> Response {
    let mut request = Request::builder()
        .method("POST")
        .uri(format!("/console/changes/{}/publish{query}", seed.change))
        .header("cookie", cookie(session))
        .header("origin", ORIGIN)
        .header("content-type", "application/x-www-form-urlencoded")
        .extension(web::security::CsrfContext::new(CSRF));
    if htmx {
        request = request.header("hx-request", "true");
    }
    app(&seed.fixture)
        .oneshot(
            request
                .body(Body::from(format!("csrf_token={CSRF}&{body}")))
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn text(response: Response) -> String {
    String::from_utf8(
        axum::body::to_bytes(response.into_body(), 2_000_000)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap()
}

fn select_one<'a>(html: &'a Html, css: &str) -> scraper::ElementRef<'a> {
    html.select(&Selector::parse(css).unwrap())
        .next()
        .unwrap_or_else(|| panic!("missing {css}"))
}

fn copy(lang: &str, key: &str) -> &'static str {
    match (lang, key) {
        ("en", "title") => "Publication could not be completed",
        ("en", "not-delivered") => {
            "This capability has not been delivered yet and cannot be enabled."
        }
        ("en", "failed") => "The prerequisites for enablement have not passed verification.",
        ("en", "unknown") => "The enablement prerequisites could not be verified.",
        ("en", "stale") => {
            "The reviewed evidence is no longer valid. The change must be reviewed and approved again."
        }
        ("en", "unchanged") => "The current state has not changed.",
        ("en", "generic") => {
            "Publication is blocked because the required prerequisites are unavailable."
        }
        ("fa", "title") => "انتشار انجام نشد",
        ("fa", "not-delivered") => "این قابلیت هنوز ارائه نشده است و امکان فعال‌سازی آن وجود ندارد.",
        ("fa", "failed") => "پیش‌نیازهای فعال‌سازی با موفقیت تأیید نشده‌اند.",
        ("fa", "unknown") => "وضعیت پیش‌نیازهای فعال‌سازی قابل تأیید نیست.",
        ("fa", "stale") => {
            "اطلاعات بررسی‌شده دیگر معتبر نیست. لازم است تغییر دوباره بررسی و تأیید شود."
        }
        ("fa", "unchanged") => "وضعیت فعلی تغییری نکرده است.",
        ("fa", "generic") => "انتشار به دلیل فراهم نبودن پیش‌نیازهای لازم مسدود شده است.",
        other => panic!("unknown copy {other:?}"),
    }
}

fn assert_flag_still_off_without_publication(seed: &Seeded) {
    let read = seed.fixture.store.try_read_committed().unwrap();
    assert!(!read.flags[&KEY].version().value(), "flag must stay OFF");
    assert_eq!(read.flag_history[&KEY].len(), 1);
    assert!(read.publications.is_empty());
    assert!(
        read.audit_entries
            .values()
            .all(|entry| entry.action() != AuditAction::Published)
    );
}

#[tokio::test]
async fn persisted_blocked_publication_is_visible_on_fresh_authorized_get() {
    let cases = [
        (
            PublicationBlockedReason::CapabilityNotDelivered,
            "not-delivered",
        ),
        (PublicationBlockedReason::InvalidatedApproval, "stale"),
        (PublicationBlockedReason::StaleBaseline, "stale"),
        (PublicationBlockedReason::EvidenceUnavailable, "stale"),
        (PublicationBlockedReason::PrerequisiteUnavailable, "generic"),
    ];
    for (reason, key) in cases {
        for lang in ["en", "fa"] {
            let seed = seeded(PASS);
            seed_blocked(&seed, reason);
            let session = session(&seed, 1).await;
            let response = get(&seed, &session, &format!("?lang={lang}"), false).await;
            assert_eq!(response.status(), StatusCode::OK);
            let html = text(response).await;
            let doc = Html::parse_document(&html);
            let article = select_one(&doc, "article.publication-status");
            assert_eq!(
                article.value().attr("data-publication-state"),
                Some("blocked"),
                "{html}"
            );
            let notice = select_one(&doc, "[data-blocked-reason]");
            assert_eq!(
                notice.value().attr("data-blocked-reason"),
                Some(reason.as_str())
            );
            let notice_text = notice.text().collect::<String>();
            assert!(
                notice_text.contains(copy(lang, key)),
                "{lang} {key}: {html}"
            );
            assert!(notice_text.contains(copy(lang, "unchanged")), "{html}");
            assert!(!html.contains("data-publication-state=\"completed\""));
            assert!(!html.contains("CapabilityNotDelivered"), "no debug output");
            let read = seed.fixture.store.try_read_committed().unwrap();
            let stored = read.publications.values().next().unwrap();
            assert_eq!(stored.state(), PublicationState::Blocked);
            assert_eq!(stored.blocked_reason(), Some(reason));
            assert!(!read.flags[&KEY].version().value());
        }
    }
}

#[tokio::test]
async fn rejected_publish_renders_localized_accessible_422_with_specific_reason() {
    // The console is composed with the code-owned registry, so whatever evidence was reviewed
    // earlier, the current trusted evidence is NotDelivered; a moved draft head is stale.
    let cases = [
        (PASS, true, "stale"),
        (CapabilityEvidence::new(false, None), false, "not-delivered"),
        (
            CapabilityEvidence::new(true, Some(false)),
            false,
            "not-delivered",
        ),
        (PASS, false, "not-delivered"),
    ];
    for (evidence, moved_head, key) in cases {
        for (lang, dir) in [("en", "ltr"), ("fa", "rtl")] {
            let seed = seeded(evidence);
            if moved_head {
                move_head(&seed);
            }
            let session = session(&seed, 2).await;
            let response = publish(
                &seed,
                &session,
                &format!("?lang={lang}&theme=dark"),
                &format!("approval_id={APPROVAL}&urgent=true"),
                false,
            )
            .await;
            assert_eq!(
                response.status(),
                if moved_head {
                    StatusCode::CONFLICT
                } else {
                    StatusCode::UNPROCESSABLE_ENTITY
                }
            );
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                "no-store",
                "{key}"
            );
            assert_eq!(response.headers()[header::VARY], "HX-Request");
            let html = text(response).await;
            assert!(!html.is_empty());
            let doc = Html::parse_document(&html);
            let root = select_one(&doc, "html");
            assert_eq!(root.value().attr("lang"), Some(lang));
            assert_eq!(root.value().attr("dir"), Some(dir));
            assert_eq!(root.value().attr("data-theme"), Some("dark"));
            let alert = select_one(&doc, "[role=\"alert\"]#publication-error");
            let alert_text = alert.text().collect::<String>();
            for expected in [
                copy(lang, "title"),
                copy(lang, key),
                copy(lang, "unchanged"),
            ] {
                assert!(alert_text.contains(expected), "{lang} {key}: {html}");
            }
            assert!(alert.value().attr("aria-labelledby").is_some());
            let form_value = select_one(
                &doc,
                "form[action$=\"/publish\"] input[name=\"approval_id\"]",
            );
            assert_eq!(form_value.value().attr("value"), Some(APPROVAL));
            let urgent = select_one(&doc, "form[action$=\"/publish\"] input[name=\"urgent\"]");
            assert!(urgent.value().attr("checked").is_some(), "urgent preserved");
            for (name, value) in [("lang", lang), ("theme", "dark")] {
                let field = select_one(
                    &doc,
                    &format!("form[action$=\"/publish\"] input[name=\"{name}\"]"),
                );
                assert_eq!(field.value().attr("value"), Some(value));
            }
            assert!(
                !html.contains("PrerequisiteUnavailable"),
                "no internal error text"
            );
            assert_flag_still_off_without_publication(&seed);
        }
    }
}

#[tokio::test]
async fn rejected_publish_via_htmx_returns_same_rejection_as_fragment() {
    let seed = seeded(CapabilityEvidence::new(false, None));
    let session = session(&seed, 3).await;
    let body = format!("approval_id={APPROVAL}&urgent=true");
    let full = publish(&seed, &session, "?lang=en", &body, false).await;
    let fragment = publish(&seed, &session, "?lang=en", &body, true).await;
    assert_eq!(full.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(fragment.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(fragment.headers()[header::VARY], "HX-Request");
    assert_eq!(fragment.headers()[header::CACHE_CONTROL], "no-store");
    let full = text(full).await;
    let fragment = text(fragment).await;
    assert!(full.contains("<!DOCTYPE html>"));
    assert!(!fragment.contains("<!DOCTYPE"));
    for expected in [
        copy("en", "title"),
        copy("en", "not-delivered"),
        copy("en", "unchanged"),
    ] {
        assert!(full.contains(expected) && fragment.contains(expected));
    }
    assert_flag_still_off_without_publication(&seed);
}

#[tokio::test]
async fn blocked_publication_get_honours_htmx_negotiation() {
    let seed = seeded(PASS);
    seed_blocked(&seed, PublicationBlockedReason::CapabilityNotDelivered);
    let session = session(&seed, 4).await;
    let response = get(&seed, &session, "?lang=en", true).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::VARY], "HX-Request");
    let html = text(response).await;
    assert!(!html.contains("<!DOCTYPE"));
    assert!(html.contains(copy("en", "not-delivered")));
}

#[tokio::test]
async fn change_page_reads_actual_flag_value_and_rejects_unrelated_publication() {
    let seed = seeded(PASS);
    seed_blocked(&seed, PublicationBlockedReason::CapabilityNotDelivered);
    let session = session(&seed, 6).await;
    seed.fixture.store.seed(|state| {
        let version = FlagVersion::new(
            id("019a53a0-7000-7000-8000-000000000009"),
            KEY,
            true,
            seed.creator,
            seed.now,
        );
        state.flags.insert(KEY, FlagRecord::new(version.clone()));
        state.flag_history.get_mut(&KEY).unwrap().push(version);
    });
    let response = get(&seed, &session, "?lang=en", false).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = Html::parse_document(&text(response).await);
    assert_eq!(
        select_one(&html, ".change-summary dd strong")
            .text()
            .collect::<String>(),
        "true"
    );

    let other = id("019a53a0-7300-7000-8000-000000000009");
    seed.fixture.store.seed(|state| {
        state.changes.insert(
            other,
            ChangeDraft::new(
                other,
                ChangeSubject::Flag(KEY),
                id("019a53a0-7000-7000-8000-000000000001"),
                seed.creator,
            ),
        );
    });
    let response = app(&seed.fixture)
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/console/changes/{other}?publication=019a53a0-7700-7000-8000-000000000001"
                ))
                .header("cookie", cookie(&session))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn rejection_does_not_weaken_authentication_authorization_or_csrf() {
    let seed = seeded(CapabilityEvidence::new(false, None));
    let body = format!("approval_id={APPROVAL}&urgent=true");

    let unauthenticated = publish(&seed, "missing-session", "?lang=en", &body, false).await;
    assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);
    assert!(text(unauthenticated).await.is_empty());

    let revoked = session(&seed, 5).await;
    seed.fixture.store.seed(|state| {
        state.admins.insert(
            seed.creator,
            AdminState::new(seed.creator, Eligibility::Revoked, SecurityEpoch::new(0)),
        );
    });
    let denied = publish(&seed, &revoked, "?lang=en", &body, false).await;
    assert!(
        matches!(
            denied.status(),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
        ),
        "revoked session must keep its auth rejection, got {}",
        denied.status()
    );
    assert!(text(denied).await.is_empty());

    let forged = app(&seed.fixture)
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/console/changes/{}/publish", seed.change))
                .header("cookie", cookie(&revoked))
                .header("origin", "https://evil.example")
                .header("content-type", "application/x-www-form-urlencoded")
                .extension(web::security::CsrfContext::new(CSRF))
                .body(Body::from(format!("csrf_token={CSRF}&{body}")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forged.status(), StatusCode::FORBIDDEN);

    let bad_token = app(&seed.fixture)
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/console/changes/{}/publish", seed.change))
                .header("cookie", cookie(&revoked))
                .header("origin", ORIGIN)
                .header("content-type", "application/x-www-form-urlencoded")
                .extension(web::security::CsrfContext::new(CSRF))
                .body(Body::from(format!("csrf_token=wrong&{body}")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_token.status(), StatusCode::FORBIDDEN);
    assert_flag_still_off_without_publication(&seed);
}

#[tokio::test]
async fn rejected_post_preserves_persisted_blocked_reason_and_identity() {
    let seed = seeded(PASS);
    seed_blocked(&seed, PublicationBlockedReason::InvalidatedApproval);
    let session = session(&seed, 7).await;
    for hx in [false, true] {
        let response = publish(
            &seed,
            &session,
            "?lang=en",
            &format!("approval_id={APPROVAL}&urgent=true"),
            hx,
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let html = Html::parse_document(&text(response).await);
        let persisted = select_one(&html, "[data-blocked-reason]");
        assert_eq!(
            persisted.value().attr("data-blocked-reason"),
            Some("invalidated_approval")
        );
        assert!(
            persisted
                .text()
                .collect::<String>()
                .contains(copy("en", "stale"))
        );
        assert!(
            select_one(&html, "article.publication-status")
                .text()
                .collect::<String>()
                .contains("019a53a0-7700-7000-8000-000000000001")
        );
    }
    let read = seed.fixture.store.try_read_committed().unwrap();
    assert!(!read.flags[&KEY].version().value());
    assert_eq!(read.publications.len(), 1);
    assert!(
        read.audit_entries
            .values()
            .all(|entry| entry.action() != AuditAction::Published)
    );
}
