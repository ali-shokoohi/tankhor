use identity::{
    domain::deletion::{DeletionDisposition, DeletionTerms, RecoveryDays, allows_personal_start},
    ports::{
        AccountRecord, AccountState, EncryptedPhone, OperationKey, PhoneDigest, PhoneRecord,
        Preferences, Tokens,
    },
};
use kernel::{
    error::{DomainError, ErrorCategory, ErrorCode},
    locale::{Locale, Theme},
};
use time::{Duration, OffsetDateTime, PrimitiveDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

fn id(index: u8) -> String {
    format!("01890a00-0000-7000-8000-{index:012x}")
}

fn account() -> AccountRecord {
    AccountRecord {
        id: id(1).parse().unwrap(),
        phone: PhoneRecord {
            digest: PhoneDigest::new([1; 32]),
            encrypted: EncryptedPhone::from_envelope(vec![1]),
        },
        state: AccountState::Active,
        generation: 4,
        phone_version: 2,
        version: 8,
        preferences: Preferences {
            locale: Locale::default(),
            theme: Theme::default(),
        },
    }
}

fn terms(account: &AccountRecord, days: RecoveryDays, at: OffsetDateTime) -> DeletionTerms {
    DeletionTerms::review(
        account,
        days,
        id(3).parse().unwrap(),
        Tokens(120),
        OperationKey::new([4; 32]),
        at,
        Duration::minutes(1),
    )
    .unwrap()
}

#[test]
fn published_bounds_and_frozen_deadline() {
    let mut account = account();
    assert!(RecoveryDays::try_new(13).is_err());
    assert!(RecoveryDays::try_new(91).is_err());
    for days in [14, 30, 90] {
        let window = RecoveryDays::try_new(days).unwrap();
        assert_eq!(
            terms(&account, window, NOW).deadline(),
            NOW + Duration::days(days)
        );
    }
    let original = terms(&account, RecoveryDays::DEFAULT, NOW);
    let accepted = NOW + Duration::seconds(30);
    let (frozen, generation) = original
        .freeze(
            &account,
            id(2).parse().unwrap(),
            OperationKey::new([8; 32]),
            accepted,
        )
        .unwrap();
    assert_eq!(frozen.accepted_at, accepted);
    assert_eq!(frozen.deadline, NOW + Duration::days(30));
    assert_eq!(frozen.disclosed, Tokens(120));
    assert_eq!(frozen.setting, id(3).parse().unwrap());
    assert_eq!(generation, account.generation + 1);

    let shorter = terms(&account, RecoveryDays::try_new(14).unwrap(), NOW);
    assert_eq!(shorter.deadline(), NOW + Duration::days(14));
    assert_eq!(frozen.deadline, original.deadline());

    account.state = AccountState::PendingDeletion(frozen.id);
    assert!(
        original
            .freeze(
                &account,
                id(9).parse().unwrap(),
                OperationKey::new([9; 32]),
                accepted
            )
            .is_err()
    );
}

#[test]
fn stale_terms_bad_clock_and_overflow_refuse_confirmation() {
    let mut account = account();
    let reviewed = terms(&account, RecoveryDays::DEFAULT, NOW);
    let freeze = |account: &AccountRecord, now| {
        reviewed.freeze(
            account,
            id(2).parse().unwrap(),
            OperationKey::new([8; 32]),
            now,
        )
    };
    assert!(freeze(&account, NOW - Duration::nanoseconds(1)).is_err());
    assert!(freeze(&account, NOW + Duration::minutes(1)).is_err());
    account.version += 1;
    assert!(freeze(&account, NOW).is_err());
    let mut account = self::account();
    account.generation = u64::MAX;
    assert!(freeze(&account, NOW).is_err());
    assert!(
        DeletionTerms::review(
            &account,
            RecoveryDays::DEFAULT,
            id(3).parse().unwrap(),
            Tokens(120),
            OperationKey::new([4; 32]),
            PrimitiveDateTime::MAX.assume_utc(),
            Duration::minutes(1)
        )
        .is_err()
    );
}

#[test]
fn recovery_closes_at_exact_deadline_and_requires_current_pending_state() {
    let mut account = account();
    let reviewed = terms(&account, RecoveryDays::DEFAULT, NOW);
    let (frozen, _) = reviewed
        .freeze(
            &account,
            id(2).parse().unwrap(),
            OperationKey::new([8; 32]),
            NOW,
        )
        .unwrap();
    account.state = AccountState::PendingDeletion(frozen.id);
    let before = frozen.deadline - Duration::nanoseconds(1);
    let after = frozen.deadline + Duration::nanoseconds(1);
    assert_eq!(
        DeletionDisposition::pending(&account, &frozen, Ok(before)).unwrap(),
        Some(DeletionDisposition::Recoverable)
    );
    for now in [frozen.deadline, after] {
        assert_eq!(
            DeletionDisposition::pending(&account, &frozen, Ok(now)).unwrap(),
            Some(DeletionDisposition::Due)
        );
    }
    let clock_error = DomainError::new(ErrorCategory::Unavailable, ErrorCode::SourceExhausted);
    assert!(DeletionDisposition::pending(&account, &frozen, Err(clock_error)).is_err());
    for state in [
        AccountState::Blocked,
        AccountState::Deactivated,
        AccountState::Active,
        AccountState::PendingDeletion(id(9).parse().unwrap()),
    ] {
        account.state = state;
        assert_eq!(
            DeletionDisposition::pending(&account, &frozen, Ok(before)).unwrap(),
            None
        );
    }
}

#[test]
fn pending_denies_starts_without_cancelling_work() {
    assert!(allows_personal_start(AccountState::Active));
    assert!(!allows_personal_start(AccountState::PendingDeletion(
        id(2).parse().unwrap()
    )));
    assert!(!allows_personal_start(AccountState::Blocked));
    assert!(!allows_personal_start(AccountState::Deactivated));
}
