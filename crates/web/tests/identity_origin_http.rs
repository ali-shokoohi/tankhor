#[path = "support/identity.rs"]
mod support;

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, Method, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use identity::{
    application::origins::Handoff,
    domain::origin::{
        AccountSection, Effect, Intent, ItemRef, Origin, PriorSelection, SavedItem, TryOnTarget,
    },
    ports::{OperationKey, SubmissionOutcome},
};
use kernel::ids::AccountId;
use scraper::{Html as Document, Selector};
use support::{Browser, Fixture, PHONE, Page};
use web::identity::signin::{IdentityDestinations, IdentityWeb};

const SEND: &str = "/sign-in/send";
const VERIFY: &str = "/sign-in/verify";
const CANCEL: &str = "/sign-in/cancel";
const PUBLIC: &str = "/test-consumer/public";
const PERSONAL: &str = "/test-consumer/personal";
const RESUME: &str = "/test-consumer/resume";

#[derive(Default)]
struct Consumer(Mutex<BTreeSet<OperationKey>>);

impl IdentityDestinations for Consumer {
    fn resume_path(&self, _: AccountId, _: &Intent, _: Effect) -> Option<&'static str> {
        Some(RESUME)
    }

    fn cancelled(&self, previous: &PriorSelection, hx: bool) -> Response {
        selection(&previous_label(previous), hx).into_response()
    }
}

impl Consumer {
    fn consume(&self, handoff: &Handoff, hx: bool) -> Response {
        if handoff.effect == Effect::SaveOnce {
            self.0.lock().unwrap().insert(handoff.action_key);
        }
        selection(&intent_label(&handoff.intent, handoff.effect), hx).into_response()
    }
}

fn id(item: ItemRef) -> u8 {
    item.as_bytes()[0]
}

fn item(n: u8) -> ItemRef {
    ItemRef::new([n; 16])
}

fn ids(items: &[ItemRef]) -> String {
    items
        .iter()
        .copied()
        .map(id)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn saved(item: SavedItem) -> String {
    match item {
        SavedItem::Model(n) => format!("model {}", id(n)),
        SavedItem::Style(n) => format!("style {}", id(n)),
        SavedItem::Assembly(n) => format!("assembly {}", id(n)),
    }
}

fn try_on(style: ItemRef, garment: ItemRef, target: TryOnTarget) -> String {
    let target = match target {
        TryOnTarget::ExistingPhoto(n) => format!("existing photo {}", id(n)),
        TryOnTarget::PendingPhoto(n) => format!("pending photo {}", id(n)),
    };
    format!("style {}, garment {}, {target}", id(style), id(garment))
}

fn intent_label(intent: &Intent, effect: Effect) -> String {
    match *intent {
        Intent::Account(section) => format!("Account {section:?}"),
        Intent::TryOn {
            style,
            garment,
            target,
            paid,
        } => {
            assert_eq!(effect, Effect::Review);
            format!(
                "{} review: {}",
                if paid { "Paid" } else { "Free" },
                try_on(style, garment, target)
            )
        }
        Intent::SetAside(n) => format!("Saved garment {}", id(n)),
        Intent::PermanentPhoto(n) => {
            assert_eq!(effect, Effect::RequirePhotoConsent);
            format!(
                "Photo {}: consent and AI-processing notice required before permanent save",
                id(n)
            )
        }
        Intent::Saved(n) => format!("Saved bucket: {}", saved(n)),
        Intent::Ring { model, ref styles } => {
            format!("Model {} styles preselected: {}", id(model), ids(styles))
        }
        Intent::Sample {
            sample,
            assembly,
            ref styles,
            ref images,
        } => format!(
            "Sample {} assembly {} styles {} images {}",
            id(sample),
            id(assembly),
            ids(styles),
            ids(images)
        ),
        Intent::CreateProject => "Styles: empty selection".into(),
    }
}

fn previous_label(prior: &PriorSelection) -> String {
    match *prior {
        PriorSelection::SafeExit => "Public selection".into(),
        PriorSelection::Account(section) => format!("Account {section:?}"),
        PriorSelection::TryOn {
            style,
            garment,
            target,
        } => format!("Public selection: {}", try_on(style, garment, target)),
        PriorSelection::Garment(n) => format!("Garment {} detail", id(n)),
        PriorSelection::Photo(n) => format!("Photo {} preview", id(n)),
        PriorSelection::Saved(n) => format!("Selected {}", saved(n)),
        PriorSelection::Lobby(Some(n)) => format!("Lobby model {} highlighted", id(n)),
        PriorSelection::Lobby(None) => "Lobby Create Project entry".into(),
        PriorSelection::Sample(n) => format!("Sample {} preview", id(n)),
    }
}

fn selection(label: &str, hx: bool) -> Html<String> {
    let panel = format!("<main id=\"selection\">{label}</main>");
    Html(if hx {
        panel
    } else {
        format!("<!doctype html><html lang=\"en\"><body>{panel}</body></html>")
    })
}

fn assert_selection(page: &Page, expected: &str) {
    assert_eq!(page.status, StatusCode::OK);
    let doc = Document::parse_document(&page.html);
    let actual = doc
        .select(&Selector::parse("#selection").unwrap())
        .next()
        .unwrap()
        .text()
        .collect::<String>();
    assert_eq!(actual, expected);
}

#[derive(Clone)]
struct StateData {
    web: IdentityWeb,
    origin: Origin,
    consumer: Arc<Consumer>,
}

fn enhanced(headers: &HeaderMap) -> bool {
    headers
        .get("HX-Request")
        .is_some_and(|value| value == "true")
}

fn app(fixture: &Fixture, consumer: Arc<Consumer>, origin: Origin) -> Router {
    let test_screens = Router::new()
        .route(
            PUBLIC,
            get(
                |State(state): State<StateData>, headers: HeaderMap| async move {
                    selection(&previous_label(state.origin.cancel()), enhanced(&headers))
                },
            ),
        )
        .route(
            PERSONAL,
            get(
                |State(state): State<StateData>, headers: HeaderMap| async move {
                    state.web.prompt(&headers, &state.origin).await
                },
            ),
        )
        .route(
            RESUME,
            get(
                |State(state): State<StateData>, headers: HeaderMap| async move {
                    match state.web.resume(&headers, RESUME).await {
                        Ok(handoff) => state.consumer.consume(&handoff, enhanced(&headers)),
                        Err(_) => StatusCode::UNAUTHORIZED.into_response(),
                    }
                },
            ),
        )
        .with_state(StateData {
            web: fixture.web.clone(),
            origin,
            consumer,
        });
    fixture.web.router().merge(test_screens)
}

struct Case {
    origin: Origin,
    resumed: &'static str,
    cancelled: &'static str,
    saves: usize,
}

#[expect(
    clippy::too_many_lines,
    reason = "one explicit matrix of all approved origins"
)]
fn cases() -> Vec<Case> {
    use PriorSelection as Prior;
    let case = |prior, intent, resumed, cancelled, saves| Case {
        origin: Origin::new(prior, intent),
        resumed,
        cancelled,
        saves,
    };
    let paid = TryOnTarget::ExistingPhoto(item(3));
    let free = TryOnTarget::PendingPhoto(item(4));
    vec![
        case(
            Prior::SafeExit,
            Intent::Account(AccountSection::Account),
            "Account Account",
            "Public selection",
            0,
        ),
        case(
            Prior::TryOn {
                style: item(1),
                garment: item(2),
                target: paid,
            },
            Intent::TryOn {
                style: item(1),
                garment: item(2),
                target: paid,
                paid: true,
            },
            "Paid review: style 1, garment 2, existing photo 3",
            "Public selection: style 1, garment 2, existing photo 3",
            0,
        ),
        case(
            Prior::TryOn {
                style: item(5),
                garment: item(6),
                target: free,
            },
            Intent::TryOn {
                style: item(5),
                garment: item(6),
                target: free,
                paid: false,
            },
            "Free review: style 5, garment 6, pending photo 4",
            "Public selection: style 5, garment 6, pending photo 4",
            0,
        ),
        case(
            Prior::Garment(item(7)),
            Intent::SetAside(item(7)),
            "Saved garment 7",
            "Garment 7 detail",
            1,
        ),
        case(
            Prior::Photo(item(8)),
            Intent::PermanentPhoto(item(8)),
            "Photo 8: consent and AI-processing notice required before permanent save",
            "Photo 8 preview",
            0,
        ),
        case(
            Prior::Saved(SavedItem::Model(item(9))),
            Intent::Saved(SavedItem::Model(item(9))),
            "Saved bucket: model 9",
            "Selected model 9",
            0,
        ),
        case(
            Prior::Saved(SavedItem::Style(item(10))),
            Intent::Saved(SavedItem::Style(item(10))),
            "Saved bucket: style 10",
            "Selected style 10",
            0,
        ),
        case(
            Prior::Saved(SavedItem::Assembly(item(11))),
            Intent::Saved(SavedItem::Assembly(item(11))),
            "Saved bucket: assembly 11",
            "Selected assembly 11",
            0,
        ),
        case(
            Prior::Lobby(Some(item(12))),
            Intent::Ring {
                model: item(12),
                styles: vec![item(13), item(14)],
            },
            "Model 12 styles preselected: 13,14",
            "Lobby model 12 highlighted",
            0,
        ),
        case(
            Prior::Sample(item(15)),
            Intent::Sample {
                sample: item(15),
                assembly: item(16),
                styles: vec![item(17), item(18)],
                images: vec![item(19), item(20)],
            },
            "Sample 15 assembly 16 styles 17,18 images 19,20",
            "Sample 15 preview",
            0,
        ),
        case(
            Prior::Lobby(None),
            Intent::CreateProject,
            "Styles: empty selection",
            "Lobby Create Project entry",
            0,
        ),
    ]
}

#[tokio::test]
async fn all_origins_resume_same_selection_or_cancel_without_action() {
    for hx in [false, true] {
        for case in cases() {
            let consumer = Arc::new(Consumer::default());
            let fixture = Fixture::new(consumer.clone(), &[SubmissionOutcome::Accepted]);
            let app = app(&fixture, consumer.clone(), case.origin);
            let mut success = Browser::default();
            assert_selection(
                &success
                    .request(&app, Method::GET, PUBLIC, hx, String::new())
                    .await,
                case.cancelled,
            );
            assert_eq!(
                success
                    .request(&app, Method::GET, RESUME, hx, String::new())
                    .await
                    .status,
                StatusCode::UNAUTHORIZED
            );
            let prompt = success
                .request(&app, Method::GET, PERSONAL, hx, String::new())
                .await;
            assert_eq!(prompt.status, StatusCode::OK);
            assert!(!prompt.html.contains("id=\"selection\""));
            let sent = success
                .request(
                    &app,
                    Method::POST,
                    SEND,
                    hx,
                    prompt.form(SEND, &[("phone", PHONE)]),
                )
                .await;
            assert_eq!(sent.status, StatusCode::OK);
            let code = fixture.latest_code();
            let verified = success
                .request(
                    &app,
                    Method::POST,
                    VERIFY,
                    hx,
                    sent.form(VERIFY, &[("code", &code)]),
                )
                .await;
            let (status, location) = if hx {
                (StatusCode::OK, "HX-Redirect")
            } else {
                (StatusCode::SEE_OTHER, "location")
            };
            assert_eq!(verified.status, status);
            assert_eq!(verified.headers[location], RESUME);
            for _ in 0..2 {
                let page = success
                    .request(&app, Method::GET, RESUME, hx, String::new())
                    .await;
                assert_selection(&page, case.resumed);
            }
            assert_eq!(consumer.0.lock().unwrap().len(), case.saves);

            let mut cancel = Browser::default();
            let prompt = cancel
                .request(&app, Method::GET, PERSONAL, hx, String::new())
                .await;
            let page = cancel
                .request(&app, Method::POST, CANCEL, hx, prompt.form(CANCEL, &[]))
                .await;
            assert_selection(&page, case.cancelled);
            assert_eq!(
                cancel
                    .request(&app, Method::GET, RESUME, hx, String::new())
                    .await
                    .status,
                StatusCode::UNAUTHORIZED
            );
            assert_eq!(consumer.0.lock().unwrap().len(), case.saves);
            assert_eq!(fixture.primary.captured().len(), 1);
            assert!(fixture.secondary.captured().is_empty());
        }
    }
}
