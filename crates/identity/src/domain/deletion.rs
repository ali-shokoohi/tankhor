//! Reviewed deletion terms and decisions based on the immutable recovery deadline.

use kernel::{
    error::{DomainError, ErrorCategory, ErrorCode},
    ids::{AccountId, DeletionRequestId, VersionId},
};
use time::{Duration, OffsetDateTime};

use crate::ports::{AccountRecord, AccountState, FrozenDeletion, OperationKey, Tokens};

/// The published recovery-window value in days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoveryDays(i64);

impl RecoveryDays {
    pub const DEFAULT: Self = Self(30);

    /// # Errors
    /// Rejects values outside the published setting's 14–90 day domain.
    pub fn try_new(days: i64) -> Result<Self, DomainError> {
        if (14..=90).contains(&days) {
            Ok(Self(days))
        } else {
            Err(invalid())
        }
    }
}

/// An immutable, expiring presentation of server-supplied deletion terms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletionTerms {
    account: AccountId,
    account_version: u64,
    generation: u64,
    setting: VersionId,
    disclosed: Tokens,
    decision: OperationKey,
    reviewed_at: OffsetDateTime,
    expires_at: OffsetDateTime,
    deadline: OffsetDateTime,
}

impl DeletionTerms {
    /// Construct terms only from a current active account and an authoritative token quote.
    ///
    /// # Errors
    /// Refuses non-active accounts, invalid lifetimes or unrepresentable deadlines.
    pub fn review(
        account: &AccountRecord,
        days: RecoveryDays,
        setting: VersionId,
        disclosed: Tokens,
        decision: OperationKey,
        now: OffsetDateTime,
        lifetime: Duration,
    ) -> Result<Self, DomainError> {
        if !allows_personal_start(account.state) || !lifetime.is_positive() {
            return Err(invalid());
        }
        Ok(Self {
            account: account.id,
            account_version: account.version,
            generation: account.generation,
            setting,
            disclosed,
            decision,
            reviewed_at: now,
            expires_at: now.checked_add(lifetime).ok_or_else(invalid)?,
            deadline: now
                .checked_add(Duration::days(days.0))
                .ok_or_else(invalid)?,
        })
    }

    #[must_use]
    pub const fn deadline(&self) -> OffsetDateTime {
        self.deadline
    }

    #[must_use]
    pub const fn amount(&self) -> Tokens {
        self.disclosed
    }

    pub(crate) fn is_current(
        &self,
        account: &AccountRecord,
        setting: VersionId,
        amount: Tokens,
        decision: OperationKey,
        now: OffsetDateTime,
    ) -> bool {
        self.valid_account_and_time(account, now)
            && self.setting == setting
            && self.disclosed == amount
            && self.decision == decision
    }

    /// Freeze exactly the reviewed terms after the service revalidates authority, consent,
    /// the published setting, and the quote under its decisive locks.
    ///
    /// # Errors
    /// Rejects stale terms, a non-active account or an exhausted generation counter.
    pub fn freeze(
        &self,
        account: &AccountRecord,
        id: DeletionRequestId,
        operation: OperationKey,
        now: OffsetDateTime,
    ) -> Result<(FrozenDeletion, u64), DomainError> {
        if !self.valid_account_and_time(account, now) {
            return Err(DomainError::new(
                ErrorCategory::Conflict,
                ErrorCode::StaleRevision,
            ));
        }
        let generation = account.generation.checked_add(1).ok_or_else(invalid)?;
        Ok((
            FrozenDeletion {
                id,
                account: self.account,
                operation,
                accepted_at: now,
                deadline: self.deadline,
                setting: self.setting,
                disclosed: self.disclosed,
            },
            generation,
        ))
    }

    fn valid_account_and_time(&self, account: &AccountRecord, now: OffsetDateTime) -> bool {
        allows_personal_start(account.state)
            && account.id == self.account
            && account.version == self.account_version
            && account.generation == self.generation
            && self.reviewed_at <= now
            && now < self.expires_at
            && now < self.deadline
    }
}

/// Recovery timing for a current request, distinct from the outcomes of later transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeletionDisposition {
    Recoverable,
    Due,
}

impl DeletionDisposition {
    /// Decide from time sampled after locking the current account and request.
    ///
    /// # Errors
    /// Propagates clock failure and rejects a clock earlier than acceptance.
    pub fn pending(
        account: &AccountRecord,
        frozen: &FrozenDeletion,
        now: Result<OffsetDateTime, DomainError>,
    ) -> Result<Option<Self>, DomainError> {
        let now = now?;
        if account.id != frozen.account || account.state != AccountState::PendingDeletion(frozen.id)
        {
            return Ok(None);
        }
        if now < frozen.accepted_at {
            return Err(invalid());
        }
        Ok(Some(if now < frozen.deadline {
            Self::Recoverable
        } else {
            Self::Due
        }))
    }
}

/// A pending deletion forbids new personal work; existing work has its own owners.
#[must_use]
pub const fn allows_personal_start(state: AccountState) -> bool {
    matches!(state, AccountState::Active)
}

const fn invalid() -> DomainError {
    DomainError::new(ErrorCategory::Validation, ErrorCode::InvalidValue)
}
