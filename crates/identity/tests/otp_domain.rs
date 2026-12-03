use std::num::NonZeroU32;

use identity::{
    domain::{
        otp::{DispatchStep, OtpPolicy, ProofReadiness, Window},
        phone::normalize_phone,
    },
    ports::{
        ChallengeRecord, ChallengeState, OtpBinding, OtpCode, ProviderSlot, RatePolicy,
        SubmissionOutcome,
    },
};
use kernel::ids::UserChallengeId;
use proptest::prelude::*;
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

proptest! {
    #[test]
    fn iranian_phone_forms_round_trip_to_one_key(tail in "[0-9]{9}") {
        let canonical = format!("+989{tail}");
        let national = format!("09{tail}");
        let persian = |text: &str| text.chars().map(|ch| {
            if ch.is_ascii_digit() { char::from_u32(0x06f0 + ch.to_digit(10).unwrap()).unwrap() }
            else { ch }
        }).collect::<String>();
        for input in [&canonical, &national, &persian(&canonical), &persian(&national)] {
            let normalized = normalize_phone(input).unwrap();
            prop_assert_eq!(normalized.expose(), canonical.as_str());
        }
    }
}

#[test]
fn rejects_bad_prefix_length_and_embedded_characters() {
    for input in [
        "09",
        "+98912345678",
        "00989123456789",
        "+988123456789",
        "09123 56789",
        "091234567890",
        "٠٩١٢٣٤٥٦٧٨٩",
        "0912345678\n",
        "\u{200e}09123456789",
    ] {
        assert!(normalize_phone(input).is_err());
    }
    assert_eq!(OtpCode::parse("001234").unwrap().expose(), b"001234");
    for input in ["12345", "1234567", "۱۲۳۴۵۶", " 23456", "12345a"] {
        assert!(OtpCode::parse(input).is_err());
    }
}

#[test]
fn otp_exact_expiry_and_replay_refused() {
    let mut challenge = ChallengeRecord {
        id: UserChallengeId::try_new("01890a00-0000-7000-8000-000000000001".parse().unwrap())
            .unwrap(),
        phone: identity::ports::PhoneDigest::new([1; 32]),
        browser: identity::ports::BindingDigest::new([2; 32]),
        binding: OtpBinding::SignIn,
        digest: identity::ports::OtpDigest::new([3; 32]),
        expires_at: NOW + Duration::seconds(30),
        resend_at: NOW + Duration::seconds(10),
        attempts_left: 2,
        state: ChallengeState::Pending,
        operation: identity::ports::OperationKey::new([4; 32]),
    };
    let before = challenge.expires_at - Duration::nanoseconds(1);
    let readiness = |record: &ChallengeRecord, now, matches| {
        ProofReadiness::check(record, record.browser, record.binding, now, matches)
    };
    assert_eq!(
        readiness(&challenge, before, true),
        ProofReadiness::Verified
    );
    assert_eq!(readiness(&challenge, before, false), ProofReadiness::Wrong);
    assert_eq!(
        readiness(&challenge, challenge.expires_at, true),
        ProofReadiness::Expired
    );
    assert_eq!(
        readiness(
            &challenge,
            challenge.expires_at + Duration::nanoseconds(1),
            true
        ),
        ProofReadiness::Expired
    );
    challenge.attempts_left = 0;
    assert_eq!(
        readiness(&challenge, before, true),
        ProofReadiness::Exhausted
    );
    challenge.state = ChallengeState::Consumed;
    assert_eq!(readiness(&challenge, before, true), ProofReadiness::Used);
    challenge.state = ChallengeState::Superseded;
    assert_eq!(
        readiness(&challenge, before, true),
        ProofReadiness::Superseded
    );
    assert_eq!(
        ProofReadiness::check(
            &challenge,
            identity::ports::BindingDigest::new([9; 32]),
            challenge.binding,
            before,
            true
        ),
        ProofReadiness::Unbound
    );
}

#[test]
fn policies_and_windows_are_finite_and_use_supplied_limits() {
    let ttl = Duration::seconds(30);
    let cooldown = Duration::seconds(10);
    let limit = NonZeroU32::new(2).unwrap();
    let rate = RatePolicy {
        phone_limit: limit,
        network_limit: limit,
        window: ttl,
    };
    let policy = OtpPolicy::new(ttl, cooldown, limit, rate, rate).unwrap();
    assert_eq!(policy.deadlines(NOW).unwrap(), (NOW + ttl, NOW + cooldown));
    assert!(
        policy
            .deadlines(time::PrimitiveDateTime::MAX.assume_utc())
            .is_err()
    );
    assert!(OtpPolicy::new(ttl, Duration::ZERO, limit, rate, rate).is_err());
    assert!(OtpPolicy::new(cooldown, ttl, limit, rate, rate).is_err());
    assert!(
        OtpPolicy::new(
            ttl,
            cooldown,
            limit,
            RatePolicy {
                window: Duration::ZERO,
                ..rate
            },
            rate
        )
        .is_err()
    );
    let (window, wait) = Window::charge(None, NOW, ttl, limit).unwrap();
    assert_eq!(wait, None);
    let (window, wait) = Window::charge(Some(window), NOW, ttl, limit).unwrap();
    assert_eq!(wait, None);
    let (window, wait) = Window::charge(Some(window), NOW + cooldown, ttl, limit).unwrap();
    assert_eq!(wait, Some(NOW + ttl));
    let (_, wait) = Window::charge(Some(window), NOW + ttl, ttl, limit).unwrap();
    assert_eq!(wait, None);
}

#[test]
fn dispatch_only_falls_back_for_definite_primary_failure_before_expiry() {
    use DispatchStep::{CodeEntry, OfferResend, TrySecondary};
    use SubmissionOutcome::{Accepted, Rejected, Unavailable, Unknown};

    let expires = NOW + Duration::seconds(10);
    for (outcome, primary, secondary) in [
        (Accepted, CodeEntry, CodeEntry),
        (Unknown, CodeEntry, CodeEntry),
        (Rejected, TrySecondary, OfferResend),
        (Unavailable, TrySecondary, OfferResend),
    ] {
        assert_eq!(
            DispatchStep::after(ProviderSlot::Primary, outcome, NOW, expires),
            primary
        );
        assert_eq!(
            DispatchStep::after(ProviderSlot::Secondary, outcome, NOW, expires),
            secondary
        );
        assert_eq!(
            DispatchStep::after(ProviderSlot::Primary, outcome, expires, expires),
            OfferResend
        );
    }
}
