//! Digest-only OTP challenges with conditional, transaction-scoped transitions.

use crate::auth_purpose::{parse_purpose, purpose_text};
use admin::domain::admin_state::SecurityEpoch;
use admin::domain::auth_state::BindingDigest;
use admin::domain::otp_state::{OtpBinding, OtpDigest, OtpInput, OtpState};
use admin::ports::otp_challenge_repository::{
    OtpChallengeRepository, OtpCheck, ProviderSlot, SubmissionCategory,
};
use kernel::error::{DomainError, ErrorCode};
use kernel::ids::{AdminId, ChallengeId};
use kernel::ports::unit_of_work::{TransactionMode, TxHandle};
use sqlx::PgConnection;
use time::OffsetDateTime;

use crate::error::{map_sql, stale};
use crate::unit_of_work::PostgresUnitOfWork;

#[derive(Clone, Debug)]
pub struct PostgresOtpChallengeRepository {
    uow: PostgresUnitOfWork,
}

impl PostgresOtpChallengeRepository {
    #[must_use]
    pub const fn new(uow: PostgresUnitOfWork) -> Self {
        Self { uow }
    }
}

#[async_trait::async_trait]
impl OtpChallengeRepository for PostgresOtpChallengeRepository {
    async fn begin_attempt(
        &self,
        tx: &mut TxHandle,
        id: ChallengeId,
        slot: ProviderSlot,
        now: OffsetDateTime,
    ) -> Result<(), DomainError> {
        let provider = provider_name(slot);
        let count = sqlx::query!("INSERT INTO admin_otp_provider_attempts(challenge_id,provider,started_at,expires_at)
            SELECT c.id,$2,$3,c.expires_at FROM admin_otp_challenges c WHERE c.id=$1 AND c.issued_at <= $3 AND c.expires_at > $3
            AND c.consumed_at IS NULL AND c.revoked_at IS NULL AND c.superseded_at IS NULL
            AND ($2='primary' OR EXISTS(SELECT 1 FROM admin_otp_provider_attempts a WHERE a.challenge_id=c.id AND a.provider='primary' AND a.outcome IN ('unknown','unavailable'))) FOR UPDATE OF c
            ON CONFLICT DO NOTHING", id.as_uuid(), provider, now).execute(self.uow.writable_connection(tx)?).await.map_err(|e|map_sql(&e))?.rows_affected();
        exactly_one(count)
    }
    async fn finish_attempt(
        &self,
        tx: &mut TxHandle,
        id: ChallengeId,
        slot: ProviderSlot,
        result: SubmissionCategory,
        now: OffsetDateTime,
    ) -> Result<(), DomainError> {
        let updated = sqlx::query!("UPDATE admin_otp_provider_attempts SET finalized_at=$3, outcome=$4 WHERE challenge_id=$1 AND provider=$2 AND finalized_at IS NULL AND started_at <= $3",id.as_uuid(),provider_name(slot),now,submission_text(result)).execute(self.uow.writable_connection(tx)?).await.map_err(|e|map_sql(&e))?;
        exactly_one(updated.rows_affected())?;
        self.record_submission(tx, id, result).await
    }
    async fn clean_delivery(
        &self,
        tx: &mut TxHandle,
        now: OffsetDateTime,
        batch: std::num::NonZeroU32,
    ) -> Result<u32, DomainError> {
        let count = sqlx::query_scalar!("WITH due AS (SELECT challenge_id,provider FROM admin_otp_provider_attempts WHERE expires_at <= $1::timestamptz - interval '72 hours' OR finalized_at <= $1::timestamptz - interval '24 hours' ORDER BY expires_at,challenge_id,provider LIMIT $2 FOR UPDATE SKIP LOCKED),
            removed AS (DELETE FROM admin_otp_provider_attempts a USING due WHERE a.challenge_id=due.challenge_id AND a.provider=due.provider RETURNING a.challenge_id),
            cleared AS (UPDATE admin_otp_challenges SET submission_category=NULL WHERE id IN (SELECT challenge_id FROM removed)) SELECT count(*) AS \"count!\" FROM removed",now,i64::from(batch.get())).fetch_one(self.uow.writable_connection(tx)?).await.map_err(|e|map_sql(&e))?;
        u32::try_from(count).map_err(|_| stale())
    }
    async fn next_intent(
        &self,
        tx: &mut TxHandle,
        now: OffsetDateTime,
    ) -> Result<Option<admin::ports::otp_challenge_repository::OtpIntent>, DomainError> {
        use admin::{
            domain::secrets::SecretBytes,
            ports::{
                admin_authenticator::OtpIntakeContext, admin_repository::IdentityDigest,
                otp_challenge_repository::OtpIntent,
            },
        };
        let row = sqlx::query!("SELECT id, identity_digest, browser_digest, purpose, predecessor, created_at, expires_at, recipient_envelope FROM admin_otp_delivery_work WHERE created_at <= $1 AND expires_at > $1 ORDER BY created_at, id LIMIT 1",now).fetch_optional(self.uow.readable_connection(tx)?).await.map_err(|e|map_sql(&e))?;
        row.map(|r| {
            Ok(OtpIntent {
                context: OtpIntakeContext {
                    work: ChallengeId::try_new(r.id).map_err(|_| stale())?,
                    identity: IdentityDigest::new(
                        r.identity_digest.try_into().map_err(|_| stale())?,
                    ),
                    browser: BindingDigest::new(r.browser_digest.try_into().map_err(|_| stale())?),
                    purpose: parse_purpose(&r.purpose)?,
                    predecessor: r
                        .predecessor
                        .map(ChallengeId::try_new)
                        .transpose()
                        .map_err(|_| stale())?,
                    created_at: r.created_at,
                    expires_at: r.expires_at,
                },
                recipient_envelope: SecretBytes::new(r.recipient_envelope),
            })
        })
        .transpose()
    }
    async fn take_live_intent(
        &self,
        tx: &mut TxHandle,
        work: ChallengeId,
        now: OffsetDateTime,
    ) -> Result<bool, DomainError> {
        let deleted = sqlx::query!("DELETE FROM admin_otp_delivery_work WHERE id=$1 AND created_at <= $2 AND expires_at > $2",work.as_uuid(),now).execute(self.uow.writable_connection(tx)?).await.map_err(|e|map_sql(&e))?;
        Ok(deleted.rows_affected() == 1)
    }
    async fn admit(
        &self,
        tx: &mut TxHandle,
        intent: admin::ports::otp_challenge_repository::OtpIntent,
        capacity: std::num::NonZeroU32,
    ) -> Result<admin::ports::otp_challenge_repository::Admission, DomainError> {
        use admin::ports::otp_challenge_repository::Admission;
        let conn = self.uow.writable_connection(tx)?;
        let c = &intent.context;
        if c.expires_at <= c.created_at || intent.recipient_envelope.expose().is_empty() {
            return Err(DomainError::validation(ErrorCode::InvalidValue));
        }
        // Serialize admissions across all subjects. Separate statements give the
        // capacity check a fresh READ COMMITTED snapshot after obtaining the lock.
        sqlx::query!("LOCK TABLE admin_otp_delivery_work IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut *conn)
            .await
            .map_err(|e| map_sql(&e))?;
        sqlx::query!(
            "DELETE FROM admin_otp_delivery_work WHERE expires_at <= $1",
            c.created_at
        )
        .execute(&mut *conn)
        .await
        .map_err(|e| map_sql(&e))?;
        let predecessor = c.predecessor.map(ChallengeId::as_uuid);
        let equivalent = sqlx::query_scalar!("SELECT id FROM admin_otp_delivery_work WHERE identity_digest=$1 AND browser_digest=$2 AND purpose=$3 AND predecessor IS NOT DISTINCT FROM $4::uuid",c.identity.as_bytes().as_slice(),c.browser.as_bytes().as_slice(),purpose_text(c.purpose),predecessor).fetch_optional(&mut *conn).await.map_err(|e| map_sql(&e))?;
        if equivalent.is_some() {
            return Ok(Admission::Coalesced);
        }
        let count =
            sqlx::query_scalar!(r#"SELECT count(*) AS "count!" FROM admin_otp_delivery_work"#)
                .fetch_one(&mut *conn)
                .await
                .map_err(|e| map_sql(&e))?;
        if count >= i64::from(capacity.get()) {
            return Ok(Admission::Full);
        }
        sqlx::query!("INSERT INTO admin_otp_delivery_work (id,identity_digest,browser_digest,purpose,predecessor,created_at,expires_at,recipient_envelope) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)", c.work.as_uuid(), c.identity.as_bytes().as_slice(),c.browser.as_bytes().as_slice(),purpose_text(c.purpose),predecessor,c.created_at,c.expires_at,intent.recipient_envelope.expose()).execute(conn).await.map_err(|e|map_sql(&e))?;
        Ok(Admission::Stored)
    }
    async fn find_pending_by_binding(
        &self,
        tx: &mut TxHandle,
        binding: OtpBinding,
    ) -> Result<Option<ChallengeId>, DomainError> {
        let rows = sqlx::query_scalar!(
            "SELECT id FROM admin_otp_challenges
             WHERE admin_id = $1 AND browser_digest = $2 AND purpose = $3
               AND security_epoch = $4::text::numeric AND consumed_at IS NULL
               AND superseded_at IS NULL AND revoked_at IS NULL LIMIT 2",
            binding.target.as_uuid(),
            binding.browser.as_bytes().as_slice(),
            purpose_text(binding.purpose),
            binding.epoch.value().to_string(),
        )
        .fetch_all(self.uow.readable_connection(tx)?)
        .await
        .map_err(|error| map_sql(&error))?;
        match rows.as_slice() {
            [] => Ok(None),
            [id] => Ok(Some(ChallengeId::try_new(*id).map_err(|_| stale())?)),
            _ => Err(stale()),
        }
    }

    async fn revoke_all(&self, tx: &mut TxHandle, target: AdminId) -> Result<(), DomainError> {
        let connection = self.uow.writable_connection(tx)?;
        sqlx::query!(
            "UPDATE admin_otp_challenges SET revoked_at = NOW()
             WHERE admin_id = $1 AND consumed_at IS NULL
               AND superseded_at IS NULL AND revoked_at IS NULL",
            target.as_uuid(),
        )
        .execute(connection)
        .await
        .map_err(|error| map_sql(&error))?;
        Ok(())
    }

    async fn issue(
        &self,
        tx: &mut TxHandle,
        state: OtpState,
        predecessor: Option<ChallengeId>,
    ) -> Result<(), DomainError> {
        let connection = self.uow.writable_connection(tx)?;
        let duplicate = sqlx::query_scalar!(
            "SELECT id FROM admin_otp_challenges WHERE id = $1",
            state.id().as_uuid(),
        )
        .fetch_optional(&mut *connection)
        .await
        .map_err(|error| map_sql(&error))?;
        if duplicate.is_some() {
            return Err(DomainError::conflict(ErrorCode::IdempotencyConflict));
        }
        if let Some(id) = predecessor {
            let Some(previous) = load_locked(connection, id).await? else {
                return Err(stale());
            };
            let previous_state = previous.clone().into_state()?;
            if !previous.pending()
                || previous_state.binding() != state.binding()
                || previous.max_attempts
                    != i32::try_from(state.max_attempts())
                        .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))?
                || previous.failed_attempts
                    != i32::try_from(state.failed_attempts())
                        .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))?
            {
                return Err(stale());
            }
            sqlx::query!(
                "UPDATE admin_otp_challenges SET superseded_at = $2
                 WHERE id = $1 AND consumed_at IS NULL
                   AND superseded_at IS NULL AND revoked_at IS NULL",
                id.as_uuid(),
                state.issued_at(),
            )
            .execute(&mut *connection)
            .await
            .map_err(|error| map_sql(&error))?;
        } else {
            let existing = sqlx::query_scalar!(
                "SELECT id FROM admin_otp_challenges
                 WHERE admin_id = $1 AND browser_digest = $2 AND purpose = $3
                   AND security_epoch = $4::text::numeric LIMIT 1",
                state.binding().target.as_uuid(),
                state.binding().browser.as_bytes().as_slice(),
                purpose_text(state.binding().purpose),
                state.binding().epoch.value().to_string(),
            )
            .fetch_optional(&mut *connection)
            .await
            .map_err(|error| map_sql(&error))?;
            if existing.is_some() {
                return Err(stale());
            }
        }
        let inserted = sqlx::query!(
            "INSERT INTO admin_otp_challenges (
                 id, admin_id, browser_digest, purpose, security_epoch, code_digest,
                 issued_at, expires_at, failed_attempts, max_attempts,
                 submission_category, predecessor_id
             ) VALUES ($1, $2, $3, $4, $5::text::numeric, $6, $7, $8, $9, $10,
                       'unknown', $11)
             ON CONFLICT DO NOTHING",
            state.id().as_uuid(),
            state.binding().target.as_uuid(),
            state.binding().browser.as_bytes().as_slice(),
            purpose_text(state.binding().purpose),
            state.binding().epoch.value().to_string(),
            state.digest().as_bytes().as_slice(),
            state.issued_at(),
            state.expires_at(),
            i32::try_from(state.failed_attempts())
                .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))?,
            i32::try_from(state.max_attempts())
                .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))?,
            predecessor.map(ChallengeId::as_uuid),
        )
        .execute(connection)
        .await
        .map_err(|error| map_sql(&error))?;
        if inserted.rows_affected() == 1 {
            Ok(())
        } else {
            Err(DomainError::conflict(ErrorCode::IdempotencyConflict))
        }
    }

    async fn lock(
        &self,
        tx: &mut TxHandle,
        id: ChallengeId,
    ) -> Result<Option<OtpState>, DomainError> {
        let mode = tx.mode();
        let connection = self.uow.readable_connection(tx)?;
        let row = if mode == TransactionMode::ReadWrite {
            load_locked(connection, id).await?
        } else {
            sqlx::query_as!(
                OtpRow,
                "SELECT id, admin_id, browser_digest, purpose, security_epoch::text AS \"epoch!\",
                        code_digest, issued_at, expires_at, failed_attempts, max_attempts,
                        consumed_at, superseded_at, revoked_at
                 FROM admin_otp_challenges WHERE id = $1",
                id.as_uuid(),
            )
            .fetch_optional(connection)
            .await
            .map_err(|error| map_sql(&error))?
        };
        row.map(OtpRow::into_state).transpose()
    }

    async fn record_failure(&self, tx: &mut TxHandle, check: OtpCheck) -> Result<(), DomainError> {
        let connection = self.uow.writable_connection(tx)?;
        let updated = sqlx::query!(
            "UPDATE admin_otp_challenges SET failed_attempts = failed_attempts + 1
             WHERE id = $1 AND admin_id = $2 AND browser_digest = $3 AND purpose = $4
               AND security_epoch = $5::text::numeric AND failed_attempts = $6
               AND failed_attempts < max_attempts AND issued_at <= $7 AND expires_at > $7
               AND consumed_at IS NULL AND superseded_at IS NULL AND revoked_at IS NULL",
            check.id.as_uuid(),
            check.binding.target.as_uuid(),
            check.binding.browser.as_bytes().as_slice(),
            purpose_text(check.binding.purpose),
            check.binding.epoch.value().to_string(),
            i32::try_from(check.expected_failed_attempts)
                .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))?,
            check.now,
        )
        .execute(connection)
        .await
        .map_err(|error| map_sql(&error))?;
        exactly_one(updated.rows_affected())
    }

    async fn consume_once(
        &self,
        tx: &mut TxHandle,
        check: OtpCheck,
        candidate: OtpDigest,
    ) -> Result<(), DomainError> {
        let connection = self.uow.writable_connection(tx)?;
        let updated = sqlx::query!(
            "UPDATE admin_otp_challenges SET consumed_at = $8
             WHERE id = $1 AND admin_id = $2 AND browser_digest = $3 AND purpose = $4
               AND security_epoch = $5::text::numeric AND failed_attempts = $6
               AND failed_attempts < max_attempts AND issued_at <= $7 AND expires_at > $7
               AND code_digest = $9 AND consumed_at IS NULL
               AND superseded_at IS NULL AND revoked_at IS NULL",
            check.id.as_uuid(),
            check.binding.target.as_uuid(),
            check.binding.browser.as_bytes().as_slice(),
            purpose_text(check.binding.purpose),
            check.binding.epoch.value().to_string(),
            i32::try_from(check.expected_failed_attempts)
                .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))?,
            check.now,
            check.now,
            candidate.as_bytes().as_slice(),
        )
        .execute(connection)
        .await
        .map_err(|error| map_sql(&error))?;
        exactly_one(updated.rows_affected())
    }

    async fn record_submission(
        &self,
        tx: &mut TxHandle,
        id: ChallengeId,
        category: SubmissionCategory,
    ) -> Result<(), DomainError> {
        let connection = self.uow.writable_connection(tx)?;
        let updated = sqlx::query!(
            "UPDATE admin_otp_challenges SET submission_category = $2 WHERE id = $1",
            id.as_uuid(),
            submission_text(category),
        )
        .execute(connection)
        .await
        .map_err(|error| map_sql(&error))?;
        exactly_one(updated.rows_affected())
    }

    async fn submission(
        &self,
        tx: &mut TxHandle,
        id: ChallengeId,
    ) -> Result<Option<SubmissionCategory>, DomainError> {
        let connection = self.uow.readable_connection(tx)?;
        sqlx::query_scalar!(
            "SELECT submission_category FROM admin_otp_challenges WHERE id = $1",
            id.as_uuid(),
        )
        .fetch_optional(connection)
        .await
        .map_err(|error| map_sql(&error))?
        .flatten()
        .map(|value| parse_submission(&value))
        .transpose()
    }
}

fn provider_name(slot: ProviderSlot) -> &'static str {
    match slot {
        ProviderSlot::Primary => "primary",
        ProviderSlot::Fallback => "fallback",
    }
}

#[derive(Clone)]
struct OtpRow {
    id: uuid::Uuid,
    admin_id: uuid::Uuid,
    browser_digest: Vec<u8>,
    purpose: String,
    epoch: String,
    code_digest: Vec<u8>,
    issued_at: OffsetDateTime,
    expires_at: OffsetDateTime,
    failed_attempts: i32,
    max_attempts: i32,
    consumed_at: Option<OffsetDateTime>,
    superseded_at: Option<OffsetDateTime>,
    revoked_at: Option<OffsetDateTime>,
}

impl OtpRow {
    fn pending(&self) -> bool {
        self.consumed_at.is_none() && self.superseded_at.is_none() && self.revoked_at.is_none()
    }

    fn into_state(self) -> Result<OtpState, DomainError> {
        let input = OtpInput {
            id: ChallengeId::try_new(self.id).map_err(|_| stale())?,
            binding: OtpBinding {
                target: AdminId::try_new(self.admin_id).map_err(|_| stale())?,
                browser: BindingDigest::new(self.browser_digest.try_into().map_err(|_| stale())?),
                purpose: parse_purpose(&self.purpose)?,
                epoch: SecurityEpoch::new(self.epoch.parse().map_err(|_| stale())?),
            },
            digest: OtpDigest::new(self.code_digest.try_into().map_err(|_| stale())?),
            issued_at: self.issued_at,
            expires_at: self.expires_at,
            max_attempts: self.max_attempts.try_into().map_err(|_| stale())?,
            failed_attempts: self.failed_attempts.try_into().map_err(|_| stale())?,
        };
        let mut state = OtpState::try_from(input)?;
        let binding = state.binding().clone();
        let digest = state.digest().clone();
        match (self.consumed_at, self.superseded_at, self.revoked_at) {
            (Some(_), None, None) => state
                .consume(&binding, &digest, self.issued_at)
                .map_err(|_| stale())?,
            (None, Some(_), None) => state.supersede(),
            (None, None, Some(_)) => state.revoke(),
            (None, None, None) => {}
            _ => return Err(stale()),
        }
        Ok(state)
    }
}

async fn load_locked(
    connection: &mut PgConnection,
    id: ChallengeId,
) -> Result<Option<OtpRow>, DomainError> {
    sqlx::query_as!(
        OtpRow,
        "SELECT id, admin_id, browser_digest, purpose, security_epoch::text AS \"epoch!\",
                code_digest, issued_at, expires_at, failed_attempts, max_attempts,
                consumed_at, superseded_at, revoked_at
         FROM admin_otp_challenges WHERE id = $1 FOR UPDATE",
        id.as_uuid(),
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| map_sql(&error))
}

fn exactly_one(count: u64) -> Result<(), DomainError> {
    if count == 1 { Ok(()) } else { Err(stale()) }
}

const fn submission_text(category: SubmissionCategory) -> &'static str {
    match category {
        SubmissionCategory::Accepted => "accepted",
        SubmissionCategory::Rejected => "rejected",
        SubmissionCategory::Unavailable => "unavailable",
        SubmissionCategory::Unknown => "unknown",
    }
}

fn parse_submission(value: &str) -> Result<SubmissionCategory, DomainError> {
    match value {
        "accepted" => Ok(SubmissionCategory::Accepted),
        "rejected" => Ok(SubmissionCategory::Rejected),
        "unavailable" => Ok(SubmissionCategory::Unavailable),
        "unknown" => Ok(SubmissionCategory::Unknown),
        _ => Err(stale()),
    }
}
