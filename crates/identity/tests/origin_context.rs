use identity::{
    domain::origin::{
        AccountSection, Effect, Intent, ItemRef, Origin, OriginGuard, PriorSelection, SavedItem,
        TryOnTarget,
    },
    ports::{BindingDigest, OperationKey, OriginClaims, OriginDisposition},
};
use time::{Duration, OffsetDateTime};

#[test]
fn typed_origins_round_trip_action_and_previous_selection_independently() {
    let item = |value| ItemRef::new([value; 16]);
    let style = item(1);
    let garment = item(2);
    let model = item(3);
    let photo = item(4);
    let sample = item(5);
    let assembly = item(6);
    let image = item(7);
    let prior = PriorSelection::TryOn {
        style,
        garment,
        target: TryOnTarget::ExistingPhoto(photo),
    };
    let try_on = |paid| Intent::TryOn {
        style,
        garment,
        target: TryOnTarget::ExistingPhoto(photo),
        paid,
    };
    let cases = [
        (
            PriorSelection::SafeExit,
            Intent::Account(AccountSection::Privacy),
            Effect::Navigate,
        ),
        (prior.clone(), try_on(false), Effect::Review),
        (prior, try_on(true), Effect::Review),
        (
            PriorSelection::Garment(garment),
            Intent::SetAside(garment),
            Effect::SaveOnce,
        ),
        (
            PriorSelection::Photo(photo),
            Intent::PermanentPhoto(photo),
            Effect::RequirePhotoConsent,
        ),
        (
            PriorSelection::Saved(SavedItem::Model(model)),
            Intent::Saved(SavedItem::Model(model)),
            Effect::Navigate,
        ),
        (
            PriorSelection::Saved(SavedItem::Style(style)),
            Intent::Saved(SavedItem::Style(style)),
            Effect::Navigate,
        ),
        (
            PriorSelection::Saved(SavedItem::Assembly(assembly)),
            Intent::Saved(SavedItem::Assembly(assembly)),
            Effect::Navigate,
        ),
        (
            PriorSelection::Lobby(Some(model)),
            Intent::Ring {
                model,
                styles: vec![style],
            },
            Effect::Review,
        ),
        (
            PriorSelection::Sample(sample),
            Intent::Sample {
                sample,
                assembly,
                styles: vec![style],
                images: vec![image],
            },
            Effect::Review,
        ),
        (
            PriorSelection::Lobby(None),
            Intent::CreateProject,
            Effect::Review,
        ),
    ];
    for (previous, intent, effect) in cases {
        let bytes = Origin::new(previous.clone(), intent.clone())
            .encode()
            .unwrap();
        let stored = Origin::decode(&bytes).unwrap();
        assert_eq!(stored.cancel(), &previous);
        assert_eq!(stored.resume(), (&intent, effect));
        assert!(Origin::decode(&bytes[..bytes.len() - 1]).is_err());
        let mut forged = bytes;
        forged.push(0);
        assert!(Origin::decode(&forged).is_err());
    }
    assert!(Origin::decode(b"https://external.invalid").is_err());
}

#[test]
fn origin_expiry_tamper_replay_or_other_browser_rejected() {
    let now = OffsetDateTime::UNIX_EPOCH;
    let browser_and_flow = BindingDigest::new([1; 32]);
    let origin = OperationKey::new([2; 32]);
    let claims = OriginClaims {
        origin,
        browser: browser_and_flow,
        expires_at: now + Duration::seconds(1),
    };
    let check = |authenticated, binding, disposition, at| {
        OriginGuard::fresh(authenticated, origin, binding, disposition, at)
    };
    assert!(check(Some(claims), browser_and_flow, None, now).is_ok());
    assert!(check(None, browser_and_flow, None, now).is_err());
    assert!(
        check(
            Some(OriginClaims {
                origin: OperationKey::new([9; 32]),
                ..claims
            }),
            browser_and_flow,
            None,
            now
        )
        .is_err()
    );
    assert!(check(Some(claims), BindingDigest::new([5; 32]), None, now).is_err());
    assert!(check(Some(claims), browser_and_flow, None, claims.expires_at).is_err());
    for taken in [OriginDisposition::Resume, OriginDisposition::Cancel] {
        assert!(check(Some(claims), browser_and_flow, Some(taken), now).is_err());
    }
}
