//! Pure audit search values with bounded pages and stable keyset cursors.

use std::{fmt, num::NonZeroU16, str::FromStr};

use kernel::{
    error::{DomainError, ErrorCode},
    ids::AuditId,
};
use time::OffsetDateTime;

use super::audit::{Actor, AuditAction, Subject};

pub const MAX_AUDIT_PAGE_SIZE: u16 = 100;

/// Stable ascending `(occurred_at, id)` position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct KeysetCursor {
    occurred_at: OffsetDateTime,
    id: AuditId,
}

impl KeysetCursor {
    #[must_use]
    pub const fn new(occurred_at: OffsetDateTime, id: AuditId) -> Self {
        Self { occurred_at, id }
    }

    #[must_use]
    pub const fn occurred_at(self) -> OffsetDateTime {
        self.occurred_at
    }

    #[must_use]
    pub const fn id(self) -> AuditId {
        self.id
    }

    /// Parses the opaque decimal-nanoseconds/UUID representation.
    ///
    /// # Errors
    /// Rejects malformed timestamps, identifiers, and extra fields.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        let (timestamp, id) = value.split_once(';').ok_or_else(invalid)?;
        if id.contains(';') {
            return Err(invalid());
        }
        let timestamp = timestamp.parse::<i128>().map_err(|_| invalid())?;
        let occurred_at =
            OffsetDateTime::from_unix_timestamp_nanos(timestamp).map_err(|_| invalid())?;
        let id = AuditId::from_str(id).map_err(|_| invalid())?;
        Ok(Self { occurred_at, id })
    }
}

impl fmt::Display for KeysetCursor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{};{}",
            self.occurred_at.unix_timestamp_nanos(),
            self.id
        )
    }
}

/// Exact typed filters, half-open time range, optional cursor, and finite limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditQuery {
    actor: Option<Actor>,
    action: Option<AuditAction>,
    subject: Option<Subject>,
    from: Option<OffsetDateTime>,
    until: Option<OffsetDateTime>,
    after: Option<KeysetCursor>,
    limit: NonZeroU16,
}

impl AuditQuery {
    /// # Errors
    /// Rejects an empty/backwards time range and limits outside `1..=100`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        actor: Option<Actor>,
        action: Option<AuditAction>,
        subject: Option<Subject>,
        from: Option<OffsetDateTime>,
        until: Option<OffsetDateTime>,
        after: Option<KeysetCursor>,
        limit: u16,
    ) -> Result<Self, DomainError> {
        if matches!((from, until), (Some(start), Some(end)) if end <= start)
            || !(1..=MAX_AUDIT_PAGE_SIZE).contains(&limit)
        {
            return Err(invalid());
        }
        Ok(Self {
            actor,
            action,
            subject,
            from,
            until,
            after,
            limit: NonZeroU16::new(limit).ok_or_else(invalid)?,
        })
    }

    #[must_use]
    pub const fn actor(&self) -> Option<Actor> {
        self.actor
    }

    #[must_use]
    pub const fn action(&self) -> Option<AuditAction> {
        self.action
    }

    #[must_use]
    pub const fn subject(&self) -> Option<Subject> {
        self.subject
    }

    #[must_use]
    pub const fn from(&self) -> Option<OffsetDateTime> {
        self.from
    }

    #[must_use]
    pub const fn until(&self) -> Option<OffsetDateTime> {
        self.until
    }

    #[must_use]
    pub const fn after(&self) -> Option<KeysetCursor> {
        self.after
    }

    #[must_use]
    pub const fn limit(&self) -> u16 {
        self.limit.get()
    }
}

fn invalid() -> DomainError {
    DomainError::validation(ErrorCode::InvalidValue)
}

#[cfg(test)]
mod tests {
    use kernel::ids::{AdminId, AuditId};
    use std::str::FromStr;
    use time::OffsetDateTime;

    use super::{AuditQuery, KeysetCursor};
    use crate::domain::audit::{Actor, AuditAction, Subject};

    fn timestamp() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_767_225_600).unwrap()
    }

    #[test]
    fn audit_filters_reject_unbounded_or_invalid_cursors() {
        assert!(AuditQuery::new(None, None, None, None, None, None, 0).is_err());
        assert!(AuditQuery::new(None, None, None, None, None, None, 101).is_err());
        assert!(AuditQuery::new(None, None, None, None, None, None, 100).is_ok());

        let at = timestamp();
        assert!(
            AuditQuery::new(
                None,
                None,
                None,
                Some(at + time::Duration::seconds(1)),
                Some(at),
                None,
                20,
            )
            .is_err()
        );
        assert!(AuditQuery::new(None, None, None, Some(at), Some(at), None, 20,).is_err());

        assert!(KeysetCursor::parse("not-a-cursor").is_err());
        assert!(KeysetCursor::parse("1767225600;not-a-uuid").is_err());
        assert!(KeysetCursor::parse("not-a-time;019a53a0-0000-7000-8000-000000000010").is_err());

        let admin = AdminId::from_str("019a53a0-0000-7000-8000-000000000001").unwrap();
        let event = AuditId::from_str("019a53a0-0000-7000-8000-000000000010").unwrap();
        let cursor = KeysetCursor::new(at, event);
        let parsed = KeysetCursor::parse(&cursor.to_string()).unwrap();
        assert_eq!(parsed, cursor);
        assert!(
            AuditQuery::new(
                Some(Actor::Admin(admin)),
                Some(AuditAction::SignedIn),
                Some(Subject::Admin(admin)),
                Some(at),
                Some(at + time::Duration::seconds(1)),
                Some(parsed),
                20,
            )
            .is_ok()
        );
    }
}
