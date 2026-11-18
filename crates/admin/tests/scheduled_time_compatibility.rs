//! T467: pre-migration scheduling compatibility (console time contract).

use admin::domain::scheduled_time::ScheduledTime;
use kernel::error::{ErrorCategory, ErrorCode};
use time::macros::datetime;

#[test]
fn console_preserves_upper_utc_range_and_minute_precision() {
    let now = datetime!(2026-01-01 00:00 UTC);
    let scheduled = ScheduledTime::from_console("9999-12-31T23:59", Some("UTC"), now).unwrap();
    assert_eq!(scheduled.utc(), datetime!(9999-12-31 23:59 UTC));
    assert_eq!(scheduled.zone(), "UTC");
    assert_eq!(scheduled.utc().nanosecond(), 0);
}

#[test]
fn console_accepts_local_year_above_utc_range_when_offset_brings_it_into_range() {
    let scheduled = ScheduledTime::from_console(
        "+10000-01-01T00:00",
        Some("Pacific/Kiritimati"),
        datetime!(2026-01-01 00:00 UTC),
    )
    .unwrap();
    assert_eq!(scheduled.utc(), datetime!(9999-12-31 10:00 UTC));
}

#[test]
fn console_preserves_historical_second_offset() {
    let scheduled = ScheduledTime::from_console(
        "1900-01-01T12:00",
        Some("Asia/Tehran"),
        datetime!(1899-01-01 00:00 UTC),
    )
    .unwrap();
    assert_eq!(scheduled.utc(), datetime!(1900-01-01 08:34:16 UTC));
}

#[test]
fn console_rejects_invalid_zone_case_and_excess_precision() {
    let now = datetime!(2026-01-01 00:00 UTC);
    for (local, zone) in [
        ("2026-06-01T12:00", "europe/berlin"),
        ("2026-06-01T12:00", "Etc/Unknown"),
        ("2026-06-01T12:00", "Not/AZone"),
        ("2026-06-01T12:00:01", "UTC"),
        ("2026-06-01T12:00:00.001", "UTC"),
        ("2026-03-29T02:30", "Europe/Berlin"),
        ("2026-10-25T02:30", "Europe/Berlin"),
    ] {
        let error = ScheduledTime::from_console(local, Some(zone), now).unwrap_err();
        assert_eq!(error.category(), ErrorCategory::Validation);
        assert_eq!(error.code(), ErrorCode::InvalidValue);
    }
}
