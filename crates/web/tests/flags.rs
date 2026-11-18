mod support;

use std::str::FromStr;

use admin::{
    application::seed_foundation::{SeedFoundation, SeedFoundationInput},
    domain::{
        change_revision::{ChangeSubject, ChangeValue},
        flag::launch_flags,
    },
};
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use kernel::ids::{AdminId, AuditId, SessionId};
use scraper::{Html, Selector};
use support::{CSRF, Fixture, ORIGIN, seed_console_session};
use testkit::fakes::{
    flag_repository::FakeFlagRepository, settings_repository::FakeSettingsRepository,
};
use tower::ServiceExt;
use web::{
    console::registry_router,
    i18n::ConsoleCatalog,
    security::{CookieSecurityPolicy, CsrfContext},
};

async fn seeded() -> (Fixture, AdminId, String) {
    let fixture = Fixture::new();
    let actor = AdminId::from_str("019a53a0-0000-7000-8000-000000000041").unwrap();
    let session = SessionId::from_str("019a53a0-0000-7000-8000-000000000043").unwrap();
    let token = seed_console_session(&fixture, actor, session).await;
    SeedFoundation {
        uow: fixture.services.uow.as_ref(),
        settings: &FakeSettingsRepository::new(fixture.store.clone()),
        flags: &FakeFlagRepository::new(fixture.store.clone()),
        audit: fixture.services.audit.as_ref(),
        clock: fixture.services.clock.as_ref(),
        ids: fixture.services.ids.as_ref(),
    }
    .execute(SeedFoundationInput {
        operation: AuditId::from_str("019a53a0-0000-7000-8000-000000000045").unwrap(),
        system: actor,
    })
    .await
    .unwrap();
    (fixture, actor, token)
}

fn select(css: &str) -> Selector {
    Selector::parse(css).unwrap()
}

fn text(element: scraper::ElementRef<'_>) -> String {
    element.text().collect::<Vec<_>>().join(" ")
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn flag_register_shows_six_off_states_and_truthful_readiness() {
    let (fixture, actor, token) = seeded().await;
    let catalog = ConsoleCatalog::load_authoritative().unwrap();
    let app = registry_router(
        fixture.services.clone(),
        fixture.csrf(),
        CookieSecurityPolicy::production(),
    );

    let denied = app
        .clone()
        .oneshot(
            Request::get("/console/flags?lang=en")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(denied.headers()[header::CACHE_CONTROL], "no-store");

    for (tag, locale, dir) in [
        ("en", kernel::locale::Locale::En, "ltr"),
        ("fa", kernel::locale::Locale::Fa, "rtl"),
    ] {
        for theme in ["light", "dark"] {
            let response = app
                .clone()
                .oneshot(
                    Request::get(format!("/console/flags?lang={tag}&theme={theme}"))
                        .header(
                            header::COOKIE,
                            format!("__Host-tankhor_admin_session={token}"),
                        )
                        .extension(CsrfContext::new(CSRF))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{tag}/{theme}");
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
            let html = String::from_utf8(
                to_bytes(response.into_body(), 256 * 1024)
                    .await
                    .unwrap()
                    .to_vec(),
            )
            .unwrap();
            let document = Html::parse_document(&html);
            let root = document.select(&select("html")).next().unwrap();
            assert_eq!(root.value().attr("lang"), Some(tag));
            assert_eq!(root.value().attr("dir"), Some(dir));
            assert_eq!(root.value().attr("data-theme"), Some(theme));

            let heading = document.select(&select("h1")).next().unwrap();
            assert_eq!(
                text(heading).trim(),
                catalog.format(locale, "flags-heading", &[]).unwrap()
            );

            let rows: Vec<_> = document.select(&select("li[data-flag-key]")).collect();
            let definitions = launch_flags();
            assert_eq!(rows.len(), 6, "{tag}/{theme}");
            assert_eq!(rows.len(), definitions.len());
            for (row, definition) in rows.iter().zip(&definitions) {
                let key = definition.key().as_str();
                assert_eq!(row.value().attr("data-flag-key"), Some(key));
                assert_eq!(row.value().attr("data-flag-state"), Some("off"));
                let row_text = text(*row);
                for (message, label) in [
                    (format!("flag-{key}-label"), "name"),
                    (format!("flag-{key}-description"), "description"),
                    ("flag-state-off".to_owned(), "state"),
                    ("flag-health-not-delivered".to_owned(), "health"),
                    (
                        "flag-enable-blocked".to_owned(),
                        "blocked-enable explanation",
                    ),
                    ("flag-impact-text".to_owned(), "impact preview"),
                    ("flag-result-text".to_owned(), "result"),
                    ("flag-history-heading".to_owned(), "history heading"),
                ] {
                    let expected = catalog.format(locale, &message, &[]).unwrap();
                    assert!(
                        row_text.contains(expected.trim()),
                        "{tag}/{theme} {key} lacks {label} `{message}`"
                    );
                }
                let health = row.select(&select("[data-flag-readiness]")).next().unwrap();
                assert_eq!(
                    health.value().attr("data-flag-readiness"),
                    Some("not_delivered")
                );
                let history: Vec<_> = row.select(&select(".tk-flag-history li")).collect();
                assert_eq!(history.len(), 1, "{key} history");
                let history_text = text(history[0]);
                assert!(history_text.contains("019a53a0-"));
                assert!(history_text.contains(&actor.to_string()));
                assert!(
                    !row_text.to_lowercase().contains("complete") && !row_text.contains("تکمیل‌شد")
                );

                let forms: Vec<_> = row.select(&select("form")).collect();
                assert_eq!(forms.len(), 1, "{key} draft form");
                assert_eq!(forms[0].value().attr("method"), Some("post"));
                assert_eq!(
                    forms[0].value().attr("action"),
                    Some(format!("/console/flags/{key}/drafts").as_str())
                );
                let names: Vec<_> = forms[0]
                    .select(&select("input"))
                    .filter_map(|input| input.value().attr("name"))
                    .collect();
                assert!(names.contains(&"csrf_token"));
                for forbidden in [
                    "key",
                    "health",
                    "override",
                    "readiness",
                    "minimum",
                    "maximum",
                ] {
                    assert!(!names.contains(&forbidden), "{key} exposes {forbidden}");
                }
            }
            assert_eq!(document.select(&select("form")).count(), 6);
            assert!(!html.contains("/console/flags/new"));
            assert!(!html.contains("name=\"health"));
        }
    }
}

#[tokio::test]
async fn flag_draft_form_saves_enable_proposal_through_review_path() {
    let (fixture, actor, token) = seeded().await;
    let before = fixture.store.try_read_committed().unwrap();
    let app = registry_router(
        fixture.services.clone(),
        fixture.csrf(),
        CookieSecurityPolicy::production(),
    );
    let post = |path: &str, with_session: bool| {
        let mut request = Request::post(path)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::ORIGIN, ORIGIN)
            .extension(CsrfContext::new(CSRF));
        if with_session {
            request = request.header(
                header::COOKIE,
                format!("__Host-tankhor_admin_session={token}"),
            );
        }
        request
            .body(Body::from(format!("csrf_token={CSRF}&lang=en&value=true")))
            .unwrap()
    };

    let denied = app
        .clone()
        .oneshot(post("/console/flags/ticketing/drafts", false))
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);

    let unknown = app
        .clone()
        .oneshot(post("/console/flags/unknown_flag/drafts", true))
        .await
        .unwrap();
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);

    let saved = app
        .clone()
        .oneshot(post("/console/flags/ticketing/drafts", true))
        .await
        .unwrap();
    assert_eq!(saved.status(), StatusCode::SEE_OTHER);
    assert_eq!(saved.headers()[header::CACHE_CONTROL], "no-store");
    let location = saved.headers()[header::LOCATION].to_str().unwrap();
    assert!(location.starts_with("/console/changes/"), "{location}");

    let committed = fixture.store.try_read_committed().unwrap();
    let drafts: Vec<_> = committed.changes.values().collect();
    assert_eq!(drafts.len(), 1);
    assert_eq!(location, format!("/console/changes/{}", drafts[0].id()));
    assert_eq!(drafts[0].creator(), actor);
    assert_eq!(drafts[0].revisions().len(), 1);
    let revision = drafts[0].current().unwrap();
    assert_eq!(drafts[0].head(), Some(revision.id()));
    assert_eq!(revision.change_id(), drafts[0].id());
    assert_eq!(revision.revision_number(), 1);
    assert_eq!(revision.created_by(), actor);
    assert!(revision.scheduled_at().is_none());
    assert_eq!(committed.flags, before.flags);
    assert_eq!(committed.flag_history, before.flag_history);
    assert!(committed.approvals.is_empty());
    assert!(committed.publications.is_empty());
    assert_eq!(
        drafts[0].baseline_version(),
        before.flags[&admin::domain::flag::FlagKey::Ticketing]
            .version()
            .version()
    );
    assert_eq!(
        drafts[0].subject(),
        ChangeSubject::Flag(admin::domain::flag::FlagKey::Ticketing)
    );
    assert_eq!(
        drafts[0].current().unwrap().value(),
        ChangeValue::Boolean(true)
    );
    let live = committed
        .flags
        .get(&admin::domain::flag::FlagKey::Ticketing)
        .unwrap();
    assert!(
        !live.version().value(),
        "drafting must not change the live flag"
    );
}

#[tokio::test]
async fn flag_draft_post_enforces_csrf_origin_and_canonical_key_without_writes() {
    let (fixture, _, token) = seeded().await;
    let app = registry_router(
        fixture.services.clone(),
        fixture.csrf(),
        CookieSecurityPolicy::production(),
    );
    let before = fixture.store.try_read_committed().unwrap();
    for (key, origin, context, submitted, expected) in [
        (
            "ticketing",
            Some(ORIGIN),
            true,
            "wrong",
            StatusCode::FORBIDDEN,
        ),
        ("ticketing", Some(ORIGIN), true, "", StatusCode::FORBIDDEN),
        (
            "ticketing",
            Some(ORIGIN),
            false,
            CSRF,
            StatusCode::FORBIDDEN,
        ),
        (
            "ticketing",
            Some("https://other.invalid"),
            true,
            CSRF,
            StatusCode::FORBIDDEN,
        ),
        ("ticketing", None, true, CSRF, StatusCode::FORBIDDEN),
        ("Ticketing", Some(ORIGIN), true, CSRF, StatusCode::NOT_FOUND),
        (
            "unknown_flag",
            Some(ORIGIN),
            true,
            CSRF,
            StatusCode::NOT_FOUND,
        ),
    ] {
        let mut request = Request::post(format!("/console/flags/{key}/drafts"))
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(
                header::COOKIE,
                format!("__Host-tankhor_admin_session={token}"),
            );
        if let Some(origin) = origin {
            request = request.header(header::ORIGIN, origin);
        }
        if context {
            request = request.extension(CsrfContext::new(CSRF));
        }
        let body = if submitted.is_empty() {
            "value=true".to_owned()
        } else {
            format!("csrf_token={submitted}&value=true")
        };
        let response = app
            .clone()
            .oneshot(request.body(Body::from(body)).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), expected, "{key}/{origin:?}/{context}");
        let after = fixture.store.try_read_committed().unwrap();
        assert_eq!(after.changes, before.changes);
        assert_eq!(after.audit_entries, before.audit_entries);
        assert_eq!(after.flags, before.flags);
        assert_eq!(after.flag_history, before.flag_history);
    }
}

#[tokio::test]
async fn flag_draft_post_rechecks_current_admin_and_session() {
    use admin::domain::admin_state::{AdminState, Eligibility};
    use kernel::ports::clock::Clock;

    for revoke_session in [false, true] {
        let (fixture, actor, token) = seeded().await;
        let now = fixture.clock.now().await.unwrap();
        fixture.store.seed(|state| {
            if revoke_session {
                for session in state.admin_sessions.values_mut() {
                    session.state.revoke(now);
                }
            } else {
                let current = &state.admins[&actor];
                state.admins.insert(
                    actor,
                    AdminState::new(actor, Eligibility::Deactivated, current.epoch()),
                );
            }
        });
        let before = fixture.store.try_read_committed().unwrap();
        let app = registry_router(
            fixture.services.clone(),
            fixture.csrf(),
            CookieSecurityPolicy::production(),
        );
        let response = app
            .oneshot(
                Request::post("/console/flags/ticketing/drafts")
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .header(header::ORIGIN, ORIGIN)
                    .header(
                        header::COOKIE,
                        format!("__Host-tankhor_admin_session={token}"),
                    )
                    .extension(CsrfContext::new(CSRF))
                    .body(Body::from(format!("csrf_token={CSRF}&value=true")))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let after = fixture.store.try_read_committed().unwrap();
        assert_eq!(after.changes, before.changes);
        assert_eq!(after.audit_entries, before.audit_entries);
        assert_eq!(after.flags, before.flags);
        assert_eq!(after.flag_history, before.flag_history);
    }
}
