//! Owner-approved T467 pinned-IANA policy; existing boundary tests remain intact.
use admin::domain::scheduled_time::ScheduledTime;
use kernel::error::{ErrorCategory, ErrorCode};
use time::{OffsetDateTime, macros::datetime};

#[test]
fn embedded_dataset_identity_and_zone_namespace_are_pinned() {
    assert_eq!(tzdb::VERSION, "2026b");
    assert_eq!(
        tzdb::VERSION_HASH,
        "5ec7f74f14cd2c70a0730e3690e82bd0ba889ac26c96397c16aa08005473c2c86feb47958b52e0301810c8eb908e6d8faf998ffae75b2337a912cc9e52c0f9e9"
    );
    let names =
        include_str!("../../../specs/001-admin-foundation/evidence/t467-timezone/zone-names.txt")
            .lines()
            .collect::<Vec<_>>();
    let mut actual = tzdb::TZ_NAMES
        .iter()
        .copied()
        .filter(|name| *name != "Factory")
        .collect::<Vec<_>>();
    actual.sort_unstable();
    assert_eq!(actual, names);
    for zone in names {
        assert!(
            ScheduledTime::from_console(
                "2026-01-01T12:00",
                Some(zone),
                datetime!(2025-01-01 00:00 UTC)
            )
            .is_ok(),
            "{zone}"
        );
    }
}

#[test]
fn pinned_iana_recurrence_and_backzone_replace_finite_legacy_rules() {
    let now = datetime!(-9999-01-01 00:00 UTC);
    for (local, zone, expected) in [
        (
            "2100-07-01T12:00",
            "Europe/Berlin",
            datetime!(2100-07-01 10:00 UTC),
        ),
        (
            "1900-01-01T12:00",
            "Africa/Accra",
            datetime!(1900-01-01 12:00:52 UTC),
        ),
        (
            "2050-01-01T12:00",
            "America/Vancouver",
            datetime!(2050-01-01 19:00 UTC),
        ),
    ] {
        let schedule = ScheduledTime::from_console(local, Some(zone), now).unwrap();
        assert_eq!(
            schedule.utc(),
            expected,
            "pinned IANA mapping {zone} {local}"
        );
        assert_eq!(schedule.zone(), zone);
    }
}

#[test]
fn console_grammar_and_final_utc_range_match_recorded_oracle() {
    let now = datetime!(-9999-01-01 00:00 UTC);
    for row in
        include_str!("../../../specs/001-admin-foundation/evidence/t467-timezone/parser-oracle.tsv")
            .lines()
    {
        let (input, raw) = row.rsplit_once('\t').unwrap();
        let expected = raw
            .parse::<i64>()
            .ok()
            .and_then(|seconds| OffsetDateTime::from_unix_timestamp(seconds).ok())
            .filter(|instant| *instant > now);
        let actual = ScheduledTime::from_console(input, Some("UTC"), now);
        assert_eq!(
            actual.as_ref().ok().map(ScheduledTime::utc),
            expected,
            "grammar {input:?}"
        );
        if let Err(error) = actual {
            assert_eq!(
                (error.category(), error.code()),
                (ErrorCategory::Validation, ErrorCode::InvalidValue)
            );
        }
    }
    assert!(ScheduledTime::from_console("2026-01-01T00:00", Some("Factory"), now).is_err());
}

#[test]
fn approved_stored_instant_is_not_reinterpreted_by_new_rules() {
    use admin::domain::{
        change_hash::draft_hash,
        change_revision::{ChangeDraft, ChangeRevision, ChangeSubject, ChangeValue},
        settings::SettingKey,
    };
    fn id<T: std::str::FromStr>(n: u16) -> T {
        format!("019a53a0-0000-7000-8000-{n:012x}")
            .parse()
            .ok()
            .unwrap()
    }
    let old = ScheduledTime::authorized_execution(
        datetime!(2100-07-01 11:00 UTC),
        "Europe/Berlin".into(),
    );
    let new = ScheduledTime::from_console(
        "2100-07-01T12:00",
        Some("Europe/Berlin"),
        datetime!(2026-01-01 00:00 UTC),
    )
    .unwrap();
    let draft = |schedule| {
        ChangeDraft::new(
            id(1),
            ChangeSubject::Setting(SettingKey::UploadMaxMb),
            id(2),
            id(3),
        )
        .append_revision(
            ChangeRevision::new(
                id(4),
                id(1),
                1,
                ChangeValue::Number(20),
                Some(schedule),
                id(3),
                datetime!(2026-01-01 00:00 UTC),
            ),
            None,
        )
        .unwrap()
    };
    assert_eq!(old.utc(), datetime!(2100-07-01 11:00 UTC));
    assert_ne!(
        draft_hash(&draft(old)).unwrap(),
        draft_hash(&draft(new)).unwrap()
    );
}
