//! Render every delivered foundation screen through its real HTTP router.

use std::{str::FromStr, sync::Arc};

use admin::{
    application::seed_foundation::{SeedFoundation, SeedFoundationInput},
    domain::{
        admin_state::{AdminState, Eligibility, EnrollmentPurpose, SecurityEpoch},
        audit::{
            Actor, AuditAction, AuditEntry, AuditInput, AuditMetadata, Factor, ReasonCode, Subject,
        },
        auth_state::BindingDigest,
        change_approval::Approval,
        change_preview::{EffectRule, ImpactProvenance, PopulationEvidence, PreviewReport},
        change_revision::{ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue},
        publication::{PublicationCancellationReason, PublicationRequest},
        scheduled_time::ScheduledTime,
        settings::{SettingKey, SettingValue},
    },
    ports::settings_repository::{SettingRecord, SettingVersion},
};
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
    response::Response,
};
use kernel::ids::{AdminId, AuditId, ChangeId, SessionId, VersionId};
use testkit::fakes::{
    flag_repository::FakeFlagRepository, settings_repository::FakeSettingsRepository,
};
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;
use web::{
    console::{
        admins::admin_list_router,
        audit::audit_router,
        auth::{OriginBinding, passkey_begin_router, second_factor_router, sign_in_router},
        changes::changes_router,
        enrollment::{enroll_passkey_begin_router, enroll_totp_begin_router, enrollment_router},
        publications::publications_router,
        registry_router,
    },
    i18n::ConsoleCatalog,
    security::{CookieKind, CookieSecurityPolicy, CsrfContext},
    shell::shell_router,
};

use super::{CSRF, Fixture, ORIGIN, seed_console_session, seed_enrollment, seed_primary};

#[derive(Clone, Copy, Debug)]
pub enum Screen {
    Shell,
    SignIn,
    SecondFactor,
    PasskeySignIn,
    Enrollment,
    EnrollmentPasskey,
    EnrollmentTotp,
    Admins,
    Audit,
    SettingsList,
    SettingDetail,
    Flags,
    Change,
    Publication,
    Version,
}

pub const SCREENS: [Screen; 15] = [
    Screen::Shell,
    Screen::SignIn,
    Screen::SecondFactor,
    Screen::PasskeySignIn,
    Screen::Enrollment,
    Screen::EnrollmentPasskey,
    Screen::EnrollmentTotp,
    Screen::Admins,
    Screen::Audit,
    Screen::SettingsList,
    Screen::SettingDetail,
    Screen::Flags,
    Screen::Change,
    Screen::Publication,
    Screen::Version,
];

impl Screen {
    /// Cookie policy of the router that serves this screen in the fixtures below.
    pub const fn policy(self) -> CookieSecurityPolicy {
        match self {
            Self::SignIn | Self::Change | Self::Publication | Self::Version => {
                CookieSecurityPolicy::loopback_insecure_dev()
            }
            _ => CookieSecurityPolicy::production(),
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Shell => "shell",
            Self::SignIn => "sign-in",
            Self::SecondFactor => "second-factor",
            Self::PasskeySignIn => "passkey-sign-in",
            Self::Enrollment => "enrollment",
            Self::EnrollmentPasskey => "enrollment-passkey",
            Self::EnrollmentTotp => "enrollment-totp",
            Self::Admins => "admins",
            Self::Audit => "audit",
            Self::SettingsList => "settings-list",
            Self::SettingDetail => "setting-detail",
            Self::Flags => "flags",
            Self::Change => "change",
            Self::Publication => "publication",
            Self::Version => "version",
        }
    }
}

fn id<T: FromStr>(value: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    value.parse().unwrap()
}

async fn html(response: Response, screen: Screen, context: &str) -> String {
    let status = response.status();
    let body = String::from_utf8(
        to_bytes(response.into_body(), 2_000_000)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert_eq!(
        status,
        StatusCode::OK,
        "{} failed for {context}: {body}",
        screen.name()
    );
    body
}

fn session_cookie(token: &str, cookies: CookieSecurityPolicy) -> String {
    format!("{}={token}", CookieKind::AdminSession.cookie_name(cookies))
}

fn enrollment_cookie(proof: &str, browser: &str, cookies: CookieSecurityPolicy) -> String {
    format!(
        "{}={proof}; {}={browser}",
        CookieKind::PrimaryProof.cookie_name(cookies),
        CookieKind::PrimaryCeremony.cookie_name(cookies)
    )
}

fn with_query(path: &str, selection: Option<(&str, &str)>, extra: &str) -> String {
    let mut parts = Vec::new();
    if let Some((lang, theme)) = selection {
        parts.push(format!("lang={lang}"));
        parts.push(format!("theme={theme}"));
    }
    if !extra.is_empty() {
        parts.push(extra.to_owned());
    }
    if parts.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{}", parts.join("&"))
    }
}

fn with_extra(cookie: Option<String>, extra: Option<&str>) -> Option<String> {
    match (cookie, extra) {
        (Some(cookie), Some(extra)) => Some(format!("{cookie}; {extra}")),
        (Some(cookie), None) => Some(cookie),
        (None, Some(extra)) => Some(extra.to_owned()),
        (None, None) => None,
    }
}

async fn get(app: Router, uri: String, cookie: Option<String>) -> Response {
    let mut request = Request::get(uri);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    app.oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn enrollment_begin(
    app: Router,
    path: &str,
    fixture: &Fixture,
    tail: &str,
    extra_cookie: Option<&str>,
) -> Response {
    let enrollment = seed_enrollment(fixture, EnrollmentPurpose::Addition).await;
    let cookies = CookieSecurityPolicy::production();
    app.oneshot(
        Request::post(path)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::ORIGIN, ORIGIN)
            .header(
                header::COOKIE,
                with_extra(
                    Some(enrollment_cookie(
                        &enrollment.proof,
                        &enrollment.browser,
                        cookies,
                    )),
                    extra_cookie,
                )
                .unwrap(),
            )
            .extension(CsrfContext::new(CSRF))
            .body(Body::from(format!(
                "target={}&session={}&epoch=0&purpose=addition&csrf_token={CSRF}{tail}",
                enrollment.target, enrollment.session
            )))
            .unwrap(),
    )
    .await
    .unwrap()
}

fn seed_change(fixture: &Fixture) -> ChangeId {
    let creator = id::<AdminId>("019a53a0-7100-7000-8000-000000000001");
    let reviewer = id::<AdminId>("019a53a0-7100-7000-8000-000000000002");
    let now = OffsetDateTime::from_unix_timestamp(1_767_225_600).unwrap();
    let baseline = id("019a53a0-7000-7000-8000-000000000001");
    let change = id("019a53a0-7300-7000-8000-000000000001");
    let schedule = ScheduledTime::authorized_execution(now, "Asia/Tehran".to_owned());
    let draft = ChangeDraft::new(
        change,
        ChangeSubject::new(Some(SettingKey::UploadMaxMb), None).unwrap(),
        baseline,
        creator,
    )
    .append_revision(
        ChangeRevision::new(
            id("019a53a0-7300-7000-8000-000000000002"),
            change,
            1,
            ChangeValue::Number(30),
            Some(schedule),
            creator,
            now,
        ),
        None,
    )
    .unwrap();
    let report = PreviewReport::new(
        id("019a53a0-7400-7000-8000-000000000001"),
        &draft,
        creator,
        ImpactProvenance::new("policy-v1", "source-v1", now).unwrap(),
        EffectRule::new("apply future requests only").unwrap(),
        vec![PopulationEvidence::known("future", 0)],
    )
    .unwrap();
    let approval = Approval::new(
        id("019a53a0-7500-7000-8000-000000000001"),
        reviewer,
        &report,
        now,
    )
    .unwrap();
    fixture.store.seed(|state| {
        for admin in [creator, reviewer] {
            state.admins.insert(
                admin,
                AdminState::new(admin, Eligibility::Active, SecurityEpoch::new(0)),
            );
        }
        let version = SettingVersion::new(
            baseline,
            SettingKey::UploadMaxMb,
            SettingValue::Number(20),
            creator,
            now,
        )
        .unwrap();
        state
            .settings
            .insert(SettingKey::UploadMaxMb, SettingRecord::new(version.clone()));
        state
            .setting_history
            .insert(SettingKey::UploadMaxMb, vec![version]);
        state.changes.insert(change, draft);
        state.previews.insert(report.id(), report);
        state.approvals.insert(approval.id(), approval);
    });
    change
}

#[allow(clippy::too_many_lines)]
fn seed_publication(fixture: &Fixture) -> (AdminId, VersionId, String) {
    let scheduler = id::<AdminId>("019a53a0-8100-7000-8000-000000000001");
    let approver = id::<AdminId>("019a53a0-8100-7000-8000-000000000002");
    let now = OffsetDateTime::from_unix_timestamp(1_767_225_600).unwrap();
    let baseline = id::<VersionId>("019a53a0-8200-7000-8000-000000000001");
    let published = id::<VersionId>("019a53a0-8200-7000-8000-000000000002");
    let change = id::<ChangeId>("019a53a0-8250-7000-8000-000000000001");
    let schedule = ScheduledTime::authorized_execution(now, "Asia/Tehran".to_owned());
    let draft = ChangeDraft::new(
        change,
        ChangeSubject::Setting(SettingKey::UploadMaxMb),
        baseline,
        scheduler,
    )
    .append_revision(
        ChangeRevision::new(
            id("019a53a0-8250-7000-8000-000000000002"),
            change,
            1,
            ChangeValue::Number(25),
            Some(schedule.clone()),
            scheduler,
            now,
        ),
        None,
    )
    .unwrap();
    let report = PreviewReport::new(
        id("019a53a0-8400-7000-8000-000000000001"),
        &draft,
        scheduler,
        ImpactProvenance::new("policy-v1", "source-v1", now).unwrap(),
        EffectRule::new("new requests only").unwrap(),
        vec![PopulationEvidence::known("future", 0)],
    )
    .unwrap();
    let approval = Approval::new(
        id("019a53a0-8500-7000-8000-000000000001"),
        approver,
        &report,
        now,
    )
    .unwrap();
    let scheduler_state = AdminState::new(scheduler, Eligibility::Active, SecurityEpoch::new(0));
    let publication = id("019a53a0-8600-7000-8000-000000000001");
    let mut completed = PublicationRequest::new_scheduled(
        publication,
        &scheduler_state,
        &draft,
        &approval,
        &report,
        baseline,
        &schedule,
        None,
    )
    .unwrap();
    let actual = now + Duration::minutes(75);
    completed.mark_completed(published, actual).unwrap();
    let cancelled_id = id("019a53a0-8600-7000-8000-000000000002");
    let mut cancelled = PublicationRequest::new_scheduled(
        cancelled_id,
        &scheduler_state,
        &draft,
        &approval,
        &report,
        baseline,
        &schedule,
        None,
    )
    .unwrap();
    cancelled
        .mark_cancelled(
            PublicationCancellationReason::SchedulingAdminEpochChanged,
            actual,
        )
        .unwrap();
    fixture.store.seed(|state| {
        state.admins.insert(scheduler, scheduler_state.clone());
        state.admins.insert(
            approver,
            AdminState::new(approver, Eligibility::Active, SecurityEpoch::new(0)),
        );
        let old = SettingVersion::new(
            baseline,
            SettingKey::UploadMaxMb,
            SettingValue::Number(20),
            scheduler,
            now,
        )
        .unwrap();
        let current = SettingVersion::new(
            published,
            SettingKey::UploadMaxMb,
            SettingValue::Number(25),
            scheduler,
            actual,
        )
        .unwrap();
        state
            .settings
            .insert(SettingKey::UploadMaxMb, SettingRecord::new(current.clone()));
        state
            .setting_history
            .insert(SettingKey::UploadMaxMb, vec![old, current]);
        state.publications.insert(publication, completed);
        state.publications.insert(cancelled_id, cancelled);
    });
    (scheduler, baseline, publication.to_string())
}

pub async fn render_screen(screen: Screen, lang: &str, theme: &str) -> String {
    render_screen_with(screen, Some((lang, theme)), None).await
}

/// Render a screen with an optional explicit `lang`/`theme` selection and an optional extra
/// request cookie (for example a stored presentation preference).
#[allow(clippy::too_many_lines)]
pub async fn render_screen_with(
    screen: Screen,
    selection: Option<(&str, &str)>,
    extra_cookie: Option<&str>,
) -> String {
    let tail = selection.map_or(String::new(), |(lang, theme)| {
        format!("&lang={lang}&theme={theme}")
    });
    let fixture = Fixture::new();
    let cookies = CookieSecurityPolicy::production();
    let response = match screen {
        Screen::Shell => {
            get(
                shell_router(fixture.catalog()),
                with_query("/console", selection, ""),
                with_extra(None, extra_cookie),
            )
            .await
        }
        Screen::SignIn => get(
            sign_in_router(
                Arc::new(
                    testkit::fakes::admin_authenticator::FakeAdminAuthenticator::controlled_fixture(
                    ),
                ),
                ConsoleCatalog::load_authoritative().unwrap(),
                CookieSecurityPolicy::loopback_insecure_dev(),
            ),
            with_query("/console/sign-in", selection, "return=%2Fconsole%2Fadmins"),
            with_extra(None, extra_cookie),
        )
        .await,
        Screen::SecondFactor => {
            let enrollment = seed_enrollment(&fixture, EnrollmentPurpose::Addition).await;
            second_factor_router(fixture.services.clone(), fixture.csrf(), cookies)
                .oneshot(
                    Request::get(with_query(
                        "/console/sign-in/second-factor",
                        selection,
                        &format!(
                            "target={}&session={}&epoch=0",
                            enrollment.target, enrollment.session
                        ),
                    ))
                    .header(
                        header::COOKIE,
                        with_extra(
                            Some(enrollment_cookie(
                                &enrollment.proof,
                                &enrollment.browser,
                                cookies,
                            )),
                            extra_cookie,
                        )
                        .unwrap(),
                    )
                    .extension(CsrfContext::new(CSRF))
                    .body(Body::empty())
                    .unwrap(),
                )
                .await
                .unwrap()
        }
        Screen::PasskeySignIn => {
            let (proof, browser, credential) = seed_primary(&fixture).await;
            passkey_begin_router(fixture.services.clone(), fixture.csrf(), cookies)
                .oneshot(
                    Request::post("/console/sign-in/passkey/begin")
                        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                        .header(header::ORIGIN, ORIGIN)
                        .header(
                            header::COOKIE,
                            with_extra(
                                Some(enrollment_cookie(&proof, &browser, cookies)),
                                extra_cookie,
                            )
                            .unwrap(),
                        )
                        .extension(OriginBinding(BindingDigest::new([8; 32])))
                        .extension(CsrfContext::new(CSRF))
                        .body(Body::from(format!(
                            "credential={credential}&target=019a53a0-0000-7000-8000-000000000001&session=019a53a0-0000-7000-8000-000000000003&epoch=0&csrf_token={CSRF}{tail}"
                        )))
                        .unwrap(),
                )
                .await
                .unwrap()
        }
        Screen::Enrollment => {
            let enrollment = seed_enrollment(&fixture, EnrollmentPurpose::Addition).await;
            get(
                enrollment_router(fixture.services.clone(), cookies),
                with_query(
                    "/console/access/enrol",
                    selection,
                    &format!(
                        "target={}&session={}&epoch=0&purpose=addition",
                        enrollment.target, enrollment.session
                    ),
                ),
                with_extra(
                    Some(enrollment_cookie(
                        &enrollment.proof,
                        &enrollment.browser,
                        cookies,
                    )),
                    extra_cookie,
                ),
            )
            .await
        }
        Screen::EnrollmentPasskey => {
            enrollment_begin(
                enroll_passkey_begin_router(fixture.services.clone(), fixture.csrf(), cookies),
                "/console/enrol/passkey/begin",
                &fixture,
                &tail,
                extra_cookie,
            )
            .await
        }
        Screen::EnrollmentTotp => {
            enrollment_begin(
                enroll_totp_begin_router(fixture.services.clone(), fixture.csrf(), cookies),
                "/console/enrol/totp/begin",
                &fixture,
                &tail,
                extra_cookie,
            )
            .await
        }
        Screen::Admins => {
            let admin = id("019a53a0-0000-7000-8000-000000000021");
            let token =
                seed_console_session(&fixture, admin, id("019a53a0-0000-7000-8000-000000000022"))
                    .await;
            get(
                admin_list_router(fixture.services.clone(), cookies),
                with_query("/console/admins", selection, ""),
                with_extra(Some(session_cookie(&token, cookies)), extra_cookie),
            )
            .await
        }
        Screen::Audit => {
            let admin = id::<AdminId>("019a53a0-0000-7000-8000-000000000021");
            let token =
                seed_console_session(&fixture, admin, id("019a53a0-0000-7000-8000-000000000022"))
                    .await;
            let entry = AuditEntry::try_from(AuditInput {
                id: id("019a53a0-0000-7000-8000-000000000001"),
                event_key: id("019a53a0-0001-7000-8000-000000000001"),
                actor: Some(Actor::Admin(admin)),
                action: Some(AuditAction::SignedIn),
                subject: Some(Subject::Admin(admin)),
                occurred_at: Some(OffsetDateTime::UNIX_EPOCH),
                reason: Some(ReasonCode::Authentication),
                metadata: AuditMetadata::Factor(Factor::Totp),
            })
            .unwrap();
            fixture.store.seed(|state| {
                state.audit_entries.insert(entry.id(), entry);
            });
            get(
                audit_router(fixture.services.clone(), cookies),
                with_query("/console/audit", selection, ""),
                with_extra(Some(session_cookie(&token, cookies)), extra_cookie),
            )
            .await
        }
        Screen::SettingsList | Screen::SettingDetail | Screen::Flags => {
            let actor = id::<AdminId>("019a53a0-0000-7000-8000-000000000041");
            let token = seed_console_session(
                &fixture,
                actor,
                id::<SessionId>("019a53a0-0000-7000-8000-000000000043"),
            )
            .await;
            let settings = FakeSettingsRepository::new(fixture.store.clone());
            let flags = FakeFlagRepository::new(fixture.store.clone());
            SeedFoundation {
                uow: fixture.services.uow.as_ref(),
                settings: &settings,
                flags: &flags,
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
            let path = match screen {
                Screen::SettingsList => "/console/settings",
                Screen::Flags => "/console/flags",
                _ => "/console/settings/upload_max_mb",
            }
            .to_owned();
            get(
                registry_router(fixture.services.clone(), fixture.csrf(), cookies),
                with_query(&path, selection, ""),
                with_extra(Some(session_cookie(&token, cookies)), extra_cookie),
            )
            .await
        }
        Screen::Change => {
            let change = seed_change(&fixture);
            let token = seed_console_session(
                &fixture,
                id("019a53a0-7100-7000-8000-000000000001"),
                id("019a53a0-7100-7000-8000-000000000003"),
            )
            .await;
            let dev = CookieSecurityPolicy::loopback_insecure_dev();
            get(
                changes_router(fixture.services.clone(), fixture.csrf(), dev),
                with_query(
                    &format!("/console/changes/{change}"),
                    selection,
                    "viewport=desktop",
                ),
                with_extra(Some(session_cookie(&token, dev)), extra_cookie),
            )
            .await
        }
        Screen::Publication | Screen::Version => {
            let (scheduler, baseline, publication) = seed_publication(&fixture);
            let token = seed_console_session(
                &fixture,
                scheduler,
                id("019a53a0-8700-7000-8000-000000000001"),
            )
            .await;
            let dev = CookieSecurityPolicy::loopback_insecure_dev();
            let path = if matches!(screen, Screen::Publication) {
                with_query(
                    &format!("/console/publications/{publication}"),
                    selection,
                    "",
                )
            } else {
                with_query(
                    &format!("/console/versions/{baseline}"),
                    selection,
                    "subject=setting%3Aupload_max_mb",
                )
            };
            get(
                publications_router(fixture.services.clone(), fixture.csrf(), dev),
                path,
                with_extra(Some(session_cookie(&token, dev)), extra_cookie),
            )
            .await
        }
    };
    html(response, screen, &format!("{selection:?}")).await
}
