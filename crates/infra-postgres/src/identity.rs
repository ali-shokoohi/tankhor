//! Restricted end-user identity persistence. Every operation uses the caller's unit of work.

use std::num::NonZeroU32;

use identity::ports::{
    AccountRecord, AccountRepository, AccountState, AnalyticsEvent, AnalyticsRepository,
    AuthFailure, BindingDigest, ChallengeRecord, ChallengeState, ChangeProof, ChangeProofId,
    ChangeScope, CommittedAnalytics, DispatchState, DueDeletion, EncryptedPhone, FrozenDeletion,
    IdentityAuditEvent, IdentityAuditRepository, OperationKey, OriginCategory, OriginDisposition,
    OriginRecord, OriginRepository, OriginTake, OtpBinding, OtpDigest, OtpRepository, PhoneDigest,
    PhoneRecord, Preferences, ProviderSlot, RateCharge, RateDecision, RateLimiter, RatePurpose,
    ResumeAuthority, ReviewReason, ReviewedApproval, ReviewedApprovalId, SendInspection,
    SessionDigest, SessionRecord, SessionRepository, SubmissionOutcome, Tokens,
};
use kernel::error::{DomainError, ErrorCode};
use kernel::ids::{AccountId, DeletionRequestId, UserChallengeId, UserSessionId};
use kernel::ports::unit_of_work::{TransactionMode, TxHandle};
use sqlx::Row;
use sqlx::postgres::{PgConnection, PgRow};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::{map_sql, stale, unavailable};
use crate::unit_of_work::PostgresUnitOfWork;

macro_rules! repositories {
    ($($name:ident),+ $(,)?) => {$ (
        /// Identity repository backed by the caller's PostgreSQL unit of work.
        #[derive(Clone, Debug)]
        pub struct $name(PostgresUnitOfWork);

        impl $name {
            #[must_use]
            pub const fn new(uow: PostgresUnitOfWork) -> Self {
                Self(uow)
            }
        }
    )+};
}

repositories!(
    PostgresAccountRepository,
    PostgresOtpRepository,
    PostgresIdentitySessionRepository,
    PostgresOriginRepository,
    PostgresIdentityRateLimiter,
    PostgresIdentityAuditRepository,
    PostgresAnalyticsRepository,
);

fn denied() -> DomainError {
    DomainError::unauthorised(ErrorCode::AuthenticationRequired)
}

fn invalid() -> DomainError {
    DomainError::validation(ErrorCode::InvalidValue)
}

fn reused() -> DomainError {
    DomainError::conflict(ErrorCode::IdempotencyConflict)
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "direct Result::map_err adapter drops the raw error"
)]
fn sql(error: sqlx::Error) -> DomainError {
    map_sql(&error)
}

fn stale_if_unique(error: sqlx::Error) -> DomainError {
    if error
        .as_database_error()
        .is_some_and(sqlx::error::DatabaseError::is_unique_violation)
    {
        stale()
    } else {
        sql(error)
    }
}

fn version(value: u64) -> Result<i64, DomainError> {
    i64::try_from(value).map_err(|_| invalid())
}

fn num(value: i64) -> Result<u64, DomainError> {
    u64::try_from(value).map_err(|_| unavailable())
}

fn typed<T: TryFrom<Uuid>>(uuid: Uuid) -> Result<T, DomainError> {
    T::try_from(uuid).map_err(|_| unavailable())
}

fn column<'a, T>(row: &'a PgRow, key: &str) -> Result<T, DomainError>
where
    T: sqlx::Decode<'a, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
{
    row.try_get(key).map_err(sql)
}

fn key(row: &PgRow, name: &str) -> Result<[u8; 32], DomainError> {
    column::<&[u8]>(row, name)?
        .try_into()
        .map_err(|_| unavailable())
}

// Serialize identity decisions before sampling the clock, including decisions on an
// absent lookup. Every identity writer takes the same transaction lock before touching
// identity rows, so phone swaps and cross-record lifecycle operations cannot invert it.
// Read-only queries and independent observers do not enter this short write section.
async fn writable<'a>(
    uow: &PostgresUnitOfWork,
    tx: &'a mut TxHandle,
) -> Result<&'a mut PgConnection, DomainError> {
    let conn = uow.writable_connection(tx)?;
    sqlx::query!("SELECT pg_advisory_xact_lock(1413566027, 2) AS \"locked: ()\"")
        .execute(&mut *conn)
        .await
        .map_err(sql)?;
    Ok(conn)
}

async fn decisive<'a>(
    uow: &PostgresUnitOfWork,
    tx: &'a mut TxHandle,
) -> Result<&'a mut PgConnection, DomainError> {
    if tx.mode() == TransactionMode::ReadWrite {
        writable(uow, tx).await
    } else {
        uow.readable_connection(tx)
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "consume the raw row when decoding the query result"
)]
fn account(row: PgRow) -> Result<AccountRecord, DomainError> {
    let state = match column::<&str>(&row, "state")? {
        "active" => AccountState::Active,
        "pending" => AccountState::PendingDeletion(typed(column(&row, "pending_id")?)?),
        "blocked" => AccountState::Blocked,
        "deactivated" => AccountState::Deactivated,
        _ => return Err(unavailable()),
    };
    Ok(AccountRecord {
        id: typed(column(&row, "id")?)?,
        phone: PhoneRecord {
            digest: PhoneDigest::new(key(&row, "phone_digest")?),
            encrypted: EncryptedPhone::from_envelope(column(&row, "encrypted_phone")?),
        },
        state,
        generation: num(column(&row, "generation")?)?,
        phone_version: num(column(&row, "phone_version")?)?,
        version: num(column(&row, "version")?)?,
        preferences: Preferences {
            locale: column::<&str>(&row, "locale")?
                .parse()
                .map_err(|_| unavailable())?,
            theme: column::<&str>(&row, "theme")?
                .parse()
                .map_err(|_| unavailable())?,
        },
    })
}

async fn by_account(
    conn: &mut PgConnection,
    id: AccountId,
) -> Result<Option<AccountRecord>, DomainError> {
    sqlx::query(
        "SELECT a.*, d.id AS pending_id FROM identity_accounts a
        LEFT JOIN identity_deletions d ON d.account_id=a.id AND d.status='pending' WHERE a.id=$1",
    )
    .bind(id.as_uuid())
    .fetch_optional(conn)
    .await
    .map_err(sql)?
    .map(account)
    .transpose()
}

async fn by_phone(
    conn: &mut PgConnection,
    digest: PhoneDigest,
) -> Result<Option<AccountRecord>, DomainError> {
    sqlx::query("SELECT a.*, d.id AS pending_id FROM identity_accounts a
        LEFT JOIN identity_deletions d ON d.account_id=a.id AND d.status='pending' WHERE a.phone_digest=$1")
        .bind(digest.as_bytes().as_slice()).fetch_optional(conn).await.map_err(sql)?.map(account).transpose()
}

fn active(record: Option<AccountRecord>) -> Result<AccountRecord, DomainError> {
    record
        .filter(|a| a.state == AccountState::Active)
        .ok_or_else(denied)
}

fn reason_name(reason: ReviewReason) -> &'static str {
    match reason {
        ReviewReason::LostNumber => "lost_number",
        ReviewReason::RecycledNumber => "recycled_number",
    }
}

fn reason(value: &str) -> Result<ReviewReason, DomainError> {
    match value {
        "lost_number" => Ok(ReviewReason::LostNumber),
        "recycled_number" => Ok(ReviewReason::RecycledNumber),
        _ => Err(unavailable()),
    }
}

fn origin_name(origin: OriginCategory) -> &'static str {
    match origin {
        OriginCategory::AccountAccess => "account_access",
        OriginCategory::TryOn => "tryon",
        OriginCategory::SetAside => "set_aside",
        OriginCategory::PermanentPhoto => "permanent_photo",
        OriginCategory::Saved => "saved",
        OriginCategory::RingModel => "ring_model",
        OriginCategory::Sample => "sample",
        OriginCategory::CreateProject => "create_project",
    }
}

fn slot_name(slot: ProviderSlot) -> &'static str {
    match slot {
        ProviderSlot::Primary => "primary",
        ProviderSlot::Secondary => "secondary",
    }
}

fn failure_name(reason: AuthFailure) -> &'static str {
    match reason {
        AuthFailure::Rejected => "rejected",
        AuthFailure::Unavailable => "unavailable",
        AuthFailure::Unknown => "unknown",
    }
}

fn origin_category(name: &str) -> Result<OriginCategory, DomainError> {
    match name {
        "account_access" => Ok(OriginCategory::AccountAccess),
        "tryon" => Ok(OriginCategory::TryOn),
        "set_aside" => Ok(OriginCategory::SetAside),
        "permanent_photo" => Ok(OriginCategory::PermanentPhoto),
        "saved" => Ok(OriginCategory::Saved),
        "ring_model" => Ok(OriginCategory::RingModel),
        "sample" => Ok(OriginCategory::Sample),
        "create_project" => Ok(OriginCategory::CreateProject),
        _ => Err(unavailable()),
    }
}

fn dispatch_slot(name: &str) -> Result<ProviderSlot, DomainError> {
    match name {
        "primary" => Ok(ProviderSlot::Primary),
        "secondary" => Ok(ProviderSlot::Secondary),
        _ => Err(unavailable()),
    }
}

fn auth_reason(name: &str) -> Result<AuthFailure, DomainError> {
    match name {
        "rejected" => Ok(AuthFailure::Rejected),
        "unavailable" => Ok(AuthFailure::Unavailable),
        "unknown" => Ok(AuthFailure::Unknown),
        _ => Err(unavailable()),
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "consume the raw row when decoding the relay scan"
)]
fn committed_analytics(row: PgRow) -> Result<CommittedAnalytics, DomainError> {
    let name: String = column(&row, "event_name")?;
    let origin: Option<String> = column(&row, "origin")?;
    let provider: Option<String> = column(&row, "provider")?;
    let reason: Option<String> = column(&row, "reason")?;
    let new_account: Option<bool> = column(&row, "new_account")?;
    let disclosed: Option<i64> = column(&row, "disclosed")?;
    let account: Option<Uuid> = column(&row, "account_id")?;
    let shape = |name: &str| {
        // The table's shape CHECK already binds each name to its columns; a mismatch
        // here means the row predates or bypassed the contract and must never relay.
        let shaped = origin.is_some()
            == (matches!(
                name,
                "auth_prompt_shown" | "auth_cancelled" | "auth_completed"
            ))
            && provider.is_some() == matches!(name, "auth_code_sent" | "auth_code_failed")
            && reason.is_some() == (name == "auth_code_failed")
            && new_account.is_some() == (name == "auth_completed")
            && disclosed.is_some() == (name == "account_deletion_requested")
            && account.is_some()
                == matches!(
                    name,
                    "auth_completed"
                        | "account_deletion_requested"
                        | "account_restored"
                        | "account_deleted_final"
                );
        if shaped { Ok(()) } else { Err(unavailable()) }
    };
    let event = match name.as_str() {
        "auth_prompt_shown" => {
            shape("auth_prompt_shown")?;
            AnalyticsEvent::AuthPromptShown {
                origin: origin_category(&origin.ok_or_else(unavailable)?)?,
            }
        }
        "auth_code_sent" => {
            shape("auth_code_sent")?;
            AnalyticsEvent::AuthCodeSent {
                provider: dispatch_slot(&provider.ok_or_else(unavailable)?)?,
            }
        }
        "auth_code_failed" => {
            shape("auth_code_failed")?;
            AnalyticsEvent::AuthCodeFailed {
                provider: dispatch_slot(&provider.ok_or_else(unavailable)?)?,
                reason: auth_reason(&reason.ok_or_else(unavailable)?)?,
            }
        }
        "auth_completed" => {
            shape("auth_completed")?;
            AnalyticsEvent::AuthCompleted {
                account: typed(account.ok_or_else(unavailable)?)?,
                origin: origin_category(&origin.ok_or_else(unavailable)?)?,
                new_account: new_account.ok_or_else(unavailable)?,
            }
        }
        "auth_cancelled" => {
            shape("auth_cancelled")?;
            AnalyticsEvent::AuthCancelled {
                origin: origin_category(&origin.ok_or_else(unavailable)?)?,
            }
        }
        "account_deletion_requested" => {
            shape("account_deletion_requested")?;
            AnalyticsEvent::AccountDeletionRequested {
                account: typed(account.ok_or_else(unavailable)?)?,
                disclosed: Tokens(num(disclosed.ok_or_else(unavailable)?)?),
            }
        }
        "account_restored" => {
            shape("account_restored")?;
            AnalyticsEvent::AccountRestored {
                account: typed(account.ok_or_else(unavailable)?)?,
            }
        }
        "account_deleted_final" => {
            shape("account_deleted_final")?;
            AnalyticsEvent::AccountDeletedFinal {
                account: typed(account.ok_or_else(unavailable)?)?,
            }
        }
        _ => return Err(unavailable()),
    };
    Ok(CommittedAnalytics {
        key: OperationKey::new(key(&row, "event_key")?),
        occurred_at: column(&row, "occurred_at")?,
        event,
    })
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "consume the raw row when decoding the query result"
)]
fn approval(row: PgRow) -> Result<ReviewedApproval, DomainError> {
    Ok(ReviewedApproval {
        id: ReviewedApprovalId::new(key(&row, "id")?),
        case: OperationKey::new(key(&row, "case_key")?),
        reason: reason(column(&row, "reason")?)?,
        actor: typed(column(&row, "actor_id")?)?,
        proof: ChangeProofId::new(key(&row, "proof_id")?),
        scope: ChangeScope {
            account: typed(column(&row, "account_id")?)?,
            phone_version: num(column(&row, "phone_version")?)?,
            phone: PhoneDigest::new(key(&row, "phone_digest")?),
            flow: OperationKey::new(key(&row, "flow_key")?),
        },
        expires_at: column(&row, "expires_at")?,
        consumed_at: column(&row, "consumed_at")?,
    })
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "consume the raw row when decoding the query result"
)]
fn deletion(row: PgRow) -> Result<FrozenDeletion, DomainError> {
    Ok(FrozenDeletion {
        id: typed(column(&row, "id")?)?,
        account: typed(column(&row, "account_id")?)?,
        operation: OperationKey::new(key(&row, "operation_key")?),
        accepted_at: column(&row, "accepted_at")?,
        deadline: column(&row, "deadline")?,
        setting: typed(column(&row, "setting_version")?)?,
        disclosed: Tokens(num(column(&row, "disclosed")?)?),
    })
}

async fn pending(
    conn: &mut PgConnection,
    request: DeletionRequestId,
) -> Result<Option<FrozenDeletion>, DomainError> {
    sqlx::query(
        "SELECT d.* FROM identity_deletions d JOIN identity_accounts a ON d.account_id=a.id
        WHERE d.id=$1 AND d.status='pending' AND a.state='pending'",
    )
    .bind(request.as_uuid())
    .fetch_optional(conn)
    .await
    .map_err(sql)?
    .map(deletion)
    .transpose()
}

#[async_trait::async_trait]
impl AccountRepository for PostgresAccountRepository {
    async fn lock_phone(
        &self,
        tx: &mut TxHandle,
        phone: PhoneDigest,
    ) -> Result<Option<AccountRecord>, DomainError> {
        by_phone(decisive(&self.0, tx).await?, phone).await
    }

    async fn resolve_verified_phone(
        &self,
        tx: &mut TxHandle,
        candidate: &AccountRecord,
    ) -> Result<AccountRecord, DomainError> {
        let conn = writable(&self.0, tx).await?;
        if let Some(found) = by_phone(conn, candidate.phone.digest).await? {
            return active(Some(found));
        }
        if candidate.state != AccountState::Active {
            return Err(invalid());
        }
        sqlx::query!("INSERT INTO identity_accounts (id,phone_digest,encrypted_phone,state,generation,phone_version,version,locale,theme)
            VALUES ($1,$2::bytea,$3,'active',$4,$5,$6,$7,$8)", candidate.id.as_uuid(),
            candidate.phone.digest.as_bytes().as_slice(), candidate.phone.encrypted.expose(),
            version(candidate.generation)?, version(candidate.phone_version)?, version(candidate.version)?,
            candidate.preferences.locale.as_tag(), candidate.preferences.theme.as_str())
            .execute(conn).await.map_err(stale_if_unique)?;
        Ok(candidate.clone())
    }

    async fn lock_account(
        &self,
        tx: &mut TxHandle,
        id: AccountId,
    ) -> Result<Option<AccountRecord>, DomainError> {
        by_account(decisive(&self.0, tx).await?, id).await
    }

    async fn update_preferences(
        &self,
        tx: &mut TxHandle,
        id: AccountId,
        expected: u64,
        value: Preferences,
    ) -> Result<(), DomainError> {
        let conn = writable(&self.0, tx).await?;
        if active(by_account(conn, id).await?)?.version != expected {
            return Err(stale());
        }
        sqlx::query(
            "UPDATE identity_accounts SET version=version+1,locale=$2,theme=$3 WHERE id=$1",
        )
        .bind(id.as_uuid())
        .bind(value.locale.as_tag())
        .bind(value.theme.as_str())
        .execute(conn)
        .await
        .map_err(sql)?;
        Ok(())
    }

    async fn rebind_phone(
        &self,
        tx: &mut TxHandle,
        id: AccountId,
        expected: u64,
        replacement: &PhoneRecord,
    ) -> Result<(), DomainError> {
        let conn = writable(&self.0, tx).await?;
        if by_phone(conn, replacement.digest).await?.is_some()
            || active(by_account(conn, id).await?)?.phone_version != expected
        {
            return Err(stale());
        }
        sqlx::query("UPDATE identity_accounts SET phone_digest=$2,encrypted_phone=$3,phone_version=phone_version+1,version=version+1 WHERE id=$1")
            .bind(id.as_uuid()).bind(replacement.digest.as_bytes().as_slice()).bind(replacement.encrypted.expose())
            .execute(conn).await.map_err(stale_if_unique)?;
        Ok(())
    }

    async fn put_approval(
        &self,
        tx: &mut TxHandle,
        value: &ReviewedApproval,
    ) -> Result<(), DomainError> {
        let conn = writable(&self.0, tx).await?;
        let a = active(by_account(conn, value.scope.account).await?)?;
        let proof = find_proof(conn, value.proof).await?.ok_or_else(denied)?;
        let expected = OtpBinding::ReviewedReplacement {
            case: value.case,
            scope: value.scope,
        };
        if value.consumed_at.is_some()
            || proof.consumed_at.is_some()
            || proof.binding != expected
            || proof.expires_at < value.expires_at
            || a.phone_version != value.scope.phone_version
        {
            return Err(denied());
        }
        sqlx::query("INSERT INTO identity_approvals (id,case_key,reason,actor_id,proof_id,account_id,phone_version,phone_digest,flow_key,expires_at)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)")
            .bind(value.id.as_bytes().as_slice()).bind(value.case.as_bytes().as_slice()).bind(reason_name(value.reason))
            .bind(value.actor.as_uuid()).bind(value.proof.as_bytes().as_slice()).bind(value.scope.account.as_uuid())
            .bind(version(value.scope.phone_version)?).bind(value.scope.phone.as_bytes().as_slice()).bind(value.scope.flow.as_bytes().as_slice())
            .bind(value.expires_at).execute(conn).await.map_err(stale_if_unique)?;
        Ok(())
    }

    async fn lock_approval(
        &self,
        tx: &mut TxHandle,
        id: ReviewedApprovalId,
    ) -> Result<Option<ReviewedApproval>, DomainError> {
        sqlx::query("SELECT * FROM identity_approvals WHERE id=$1")
            .bind(id.as_bytes().as_slice())
            .fetch_optional(decisive(&self.0, tx).await?)
            .await
            .map_err(sql)?
            .map(approval)
            .transpose()
    }

    async fn consume_approval(
        &self,
        tx: &mut TxHandle,
        id: ReviewedApprovalId,
        now: OffsetDateTime,
    ) -> Result<(), DomainError> {
        let changed = sqlx::query("UPDATE identity_approvals SET consumed_at=$2 WHERE id=$1 AND consumed_at IS NULL AND expires_at>$2")
            .bind(id.as_bytes().as_slice()).bind(now).execute(writable(&self.0, tx).await?).await.map_err(sql)?;
        if changed.rows_affected() == 0 {
            return Err(denied());
        }
        Ok(())
    }

    async fn freeze_deletion(
        &self,
        tx: &mut TxHandle,
        request: &FrozenDeletion,
        expected: u64,
    ) -> Result<(), DomainError> {
        let conn = writable(&self.0, tx).await?;
        if request.deadline <= request.accepted_at {
            return Err(invalid());
        }
        if active(by_account(conn, request.account).await?)?.version != expected {
            return Err(stale());
        }
        sqlx::query!("INSERT INTO identity_deletions (id,account_id,operation_key,accepted_at,deadline,setting_version,disclosed)
            VALUES ($1,$2,$3::bytea,$4,$5,$6,$7)", request.id.as_uuid(), request.account.as_uuid(),
            request.operation.as_bytes().as_slice(), request.accepted_at, request.deadline, request.setting.as_uuid(), version(request.disclosed.0)?)
            .execute(&mut *conn).await.map_err(sql)?;
        sqlx::query("UPDATE identity_accounts SET state='pending',generation=generation+1,version=version+1 WHERE id=$1")
            .bind(request.account.as_uuid()).execute(conn).await.map_err(sql)?;
        Ok(())
    }

    async fn lock_pending_deletion(
        &self,
        tx: &mut TxHandle,
        request: DeletionRequestId,
    ) -> Result<Option<FrozenDeletion>, DomainError> {
        pending(decisive(&self.0, tx).await?, request).await
    }

    async fn restore_account(
        &self,
        tx: &mut TxHandle,
        request: DeletionRequestId,
        now: OffsetDateTime,
    ) -> Result<AccountRecord, DomainError> {
        let conn = writable(&self.0, tx).await?;
        let terms = pending(conn, request)
            .await?
            .filter(|terms| now < terms.deadline)
            .ok_or_else(denied)?;
        sqlx::query("UPDATE identity_deletions SET status='restored' WHERE id=$1")
            .bind(terms.id.as_uuid())
            .execute(&mut *conn)
            .await
            .map_err(sql)?;
        sqlx::query("UPDATE identity_accounts SET state='active',version=version+1 WHERE id=$1")
            .bind(terms.account.as_uuid())
            .execute(&mut *conn)
            .await
            .map_err(sql)?;
        active(by_account(conn, terms.account).await?)
    }

    async fn scan_due(
        &self,
        tx: &mut TxHandle,
        after: Option<DueDeletion>,
        now: OffsetDateTime,
        limit: NonZeroU32,
    ) -> Result<Vec<DueDeletion>, DomainError> {
        let rows = sqlx::query!("SELECT id,deadline FROM identity_deletions
            WHERE status='pending' AND deadline <= $1 AND ($2::timestamptz IS NULL OR (deadline,id) > ($2,$3::uuid))
            ORDER BY deadline,id LIMIT $4", now, after.map(|r| r.deadline), after.map(|r| r.request.as_uuid()), i64::from(limit.get()))
            .fetch_all(self.0.readable_connection(tx)?).await.map_err(sql)?;
        rows.into_iter()
            .map(|r| {
                Ok(DueDeletion {
                    request: typed(r.id)?,
                    deadline: r.deadline,
                })
            })
            .collect()
    }

    async fn scrub_identity(
        &self,
        tx: &mut TxHandle,
        request: DeletionRequestId,
        now: OffsetDateTime,
    ) -> Result<bool, DomainError> {
        let conn = writable(&self.0, tx).await?;
        let Some(terms) = pending(conn, request)
            .await?
            .filter(|terms| terms.deadline <= now)
        else {
            return Ok(false);
        };
        scrub(conn, terms.account).await?;
        Ok(true)
    }
}

async fn scrub(conn: &mut PgConnection, id: AccountId) -> Result<(), DomainError> {
    let phone = by_account(conn, id)
        .await?
        .ok_or_else(unavailable)?
        .phone
        .digest;
    let phone = phone.as_bytes().as_slice();
    sqlx::query(
        "DELETE FROM identity_origins WHERE resume_account=$1 OR browser_digest IN (
        SELECT browser_digest FROM identity_challenges WHERE phone_digest=$2 OR bound_account=$1
            OR restore_request IN (SELECT id FROM identity_deletions WHERE account_id=$1))",
    )
    .bind(id.as_uuid())
    .bind(phone)
    .execute(&mut *conn)
    .await
    .map_err(sql)?;
    sqlx::query(
        "DELETE FROM identity_challenges WHERE phone_digest=$2 OR bound_account=$1
        OR restore_request IN (SELECT id FROM identity_deletions WHERE account_id=$1)",
    )
    .bind(id.as_uuid())
    .bind(phone)
    .execute(&mut *conn)
    .await
    .map_err(sql)?;
    sqlx::query("DELETE FROM identity_change_proofs WHERE account_id=$1")
        .bind(id.as_uuid())
        .execute(&mut *conn)
        .await
        .map_err(sql)?;
    sqlx::query("DELETE FROM identity_sessions WHERE account_id=$1")
        .bind(id.as_uuid())
        .execute(&mut *conn)
        .await
        .map_err(sql)?;
    sqlx::query("DELETE FROM identity_rate_windows WHERE phone_subject=$1")
        .bind(phone)
        .execute(&mut *conn)
        .await
        .map_err(sql)?;
    sqlx::query("DELETE FROM identity_deletions WHERE account_id=$1 AND status='restored'")
        .bind(id.as_uuid())
        .execute(&mut *conn)
        .await
        .map_err(sql)?;
    sqlx::query("UPDATE identity_deletions SET status='erased',account_id=NULL,operation_key=NULL,accepted_at=NULL,setting_version=NULL,disclosed=NULL WHERE account_id=$1 AND status='pending'")
        .bind(id.as_uuid()).execute(&mut *conn).await.map_err(sql)?;
    sqlx::query("DELETE FROM identity_accounts WHERE id=$1")
        .bind(id.as_uuid())
        .execute(conn)
        .await
        .map_err(sql)?;
    Ok(())
}

fn binding_bytes(binding: &OtpBinding) -> (Vec<u8>, Option<Uuid>, Option<Uuid>) {
    let (tag, scope, case) = match *binding {
        OtpBinding::SignIn => return (vec![0], None, None),
        OtpBinding::PendingRestore(request) => {
            let mut data = vec![1];
            data.extend_from_slice(request.as_uuid().as_bytes());
            return (data, None, Some(request.as_uuid()));
        }
        OtpBinding::OldPhone(scope) => (2, scope, None),
        OtpBinding::NewPhone(scope) => (3, scope, None),
        OtpBinding::ReviewedReplacement { case, scope } => (4, scope, Some(case)),
    };
    let mut data = vec![tag];
    data.extend_from_slice(scope.account.as_uuid().as_bytes());
    data.extend_from_slice(&scope.phone_version.to_be_bytes());
    data.extend_from_slice(scope.phone.as_bytes());
    data.extend_from_slice(scope.flow.as_bytes());
    if let Some(case) = case {
        data.extend_from_slice(case.as_bytes());
    }
    (data, Some(scope.account.as_uuid()), None)
}

fn part<const N: usize>(bytes: &[u8], offset: usize) -> Result<[u8; N], DomainError> {
    bytes
        .get(offset..offset + N)
        .and_then(|value| value.try_into().ok())
        .ok_or_else(unavailable)
}

fn decode_binding(data: &[u8]) -> Result<OtpBinding, DomainError> {
    match (data.first(), data.len()) {
        (Some(0), 1) => Ok(OtpBinding::SignIn),
        (Some(1), 17) => Ok(OtpBinding::PendingRestore(typed(Uuid::from_bytes(part(
            data, 1,
        )?))?)),
        (Some(tag @ (2 | 3)), 89) | (Some(tag @ 4), 121) => {
            let scope = ChangeScope {
                account: typed(Uuid::from_bytes(part(data, 1)?))?,
                phone_version: u64::from_be_bytes(part(data, 17)?),
                phone: PhoneDigest::new(part(data, 25)?),
                flow: OperationKey::new(part(data, 57)?),
            };
            match tag {
                2 => Ok(OtpBinding::OldPhone(scope)),
                3 => Ok(OtpBinding::NewPhone(scope)),
                _ => Ok(OtpBinding::ReviewedReplacement {
                    case: OperationKey::new(part(data, 89)?),
                    scope,
                }),
            }
        }
        _ => Err(unavailable()),
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "consume the raw row when decoding the query result"
)]
fn challenge(row: PgRow) -> Result<ChallengeRecord, DomainError> {
    Ok(ChallengeRecord {
        id: typed(column(&row, "id")?)?,
        phone: PhoneDigest::new(key(&row, "phone_digest")?),
        browser: BindingDigest::new(key(&row, "browser_digest")?),
        binding: decode_binding(column(&row, "binding")?)?,
        digest: OtpDigest::new(key(&row, "otp_digest")?),
        expires_at: column(&row, "expires_at")?,
        resend_at: column(&row, "resend_at")?,
        attempts_left: u32::try_from(column::<i64>(&row, "attempts_left")?)
            .map_err(|_| unavailable())?,
        state: match column::<&str>(&row, "state")? {
            "pending" => ChallengeState::Pending,
            "consumed" => ChallengeState::Consumed,
            "superseded" => ChallengeState::Superseded,
            _ => return Err(unavailable()),
        },
        operation: OperationKey::new(key(&row, "operation_key")?),
    })
}

fn live(record: &ChallengeRecord, now: OffsetDateTime) -> bool {
    record.state == ChallengeState::Pending && record.expires_at > now && record.attempts_left > 0
}

async fn find_challenge(
    conn: &mut PgConnection,
    id: UserChallengeId,
) -> Result<Option<ChallengeRecord>, DomainError> {
    sqlx::query("SELECT * FROM identity_challenges WHERE id=$1")
        .bind(id.as_uuid())
        .fetch_optional(conn)
        .await
        .map_err(sql)?
        .map(challenge)
        .transpose()
}

async fn find_proof(
    conn: &mut PgConnection,
    id: ChangeProofId,
) -> Result<Option<ChangeProof>, DomainError> {
    sqlx::query("SELECT * FROM identity_change_proofs WHERE id=$1")
        .bind(id.as_bytes().as_slice())
        .fetch_optional(conn)
        .await
        .map_err(sql)?
        .map(|row| {
            Ok(ChangeProof {
                id,
                binding: decode_binding(column(&row, "binding")?)?,
                expires_at: column(&row, "expires_at")?,
                consumed_at: column(&row, "consumed_at")?,
            })
        })
        .transpose()
}

fn outcome_name(outcome: SubmissionOutcome) -> &'static str {
    match outcome {
        SubmissionOutcome::Accepted => "accepted",
        SubmissionOutcome::Rejected => "rejected",
        SubmissionOutcome::Unavailable => "unavailable",
        SubmissionOutcome::Unknown => "unknown",
    }
}

async fn dispatch(
    conn: &mut PgConnection,
    id: UserChallengeId,
    secondary: bool,
) -> Result<Option<DispatchState>, DomainError> {
    let stored = sqlx::query_scalar::<_, Option<String>>(
        "SELECT outcome FROM identity_dispatches WHERE challenge_id=$1 AND secondary=$2",
    )
    .bind(id.as_uuid())
    .bind(secondary)
    .fetch_optional(conn)
    .await
    .map_err(sql)?;
    stored
        .map(|value| match value.as_deref() {
            None => Ok(DispatchState::Reserved),
            Some("accepted") => Ok(DispatchState::Recorded(SubmissionOutcome::Accepted)),
            Some("rejected") => Ok(DispatchState::Recorded(SubmissionOutcome::Rejected)),
            Some("unavailable") => Ok(DispatchState::Recorded(SubmissionOutcome::Unavailable)),
            Some("unknown") => Ok(DispatchState::Recorded(SubmissionOutcome::Unknown)),
            _ => Err(unavailable()),
        })
        .transpose()
}

#[async_trait::async_trait]
impl OtpRepository for PostgresOtpRepository {
    async fn inspect_send(
        &self,
        tx: &mut TxHandle,
        operation: OperationKey,
        phone: PhoneDigest,
        browser: BindingDigest,
        binding: &OtpBinding,
    ) -> Result<SendInspection, DomainError> {
        let conn = writable(&self.0, tx).await?;
        if let Some(row) = sqlx::query("SELECT * FROM identity_challenges WHERE operation_key=$1")
            .bind(operation.as_bytes().as_slice())
            .fetch_optional(&mut *conn)
            .await
            .map_err(sql)?
        {
            let original = challenge(row)?;
            return if original.phone == phone
                && original.browser == browser
                && original.binding == *binding
            {
                Ok(SendInspection::Existing(Box::new(original)))
            } else {
                Err(reused())
            };
        }
        let (binding, _, _) = binding_bytes(binding);
        let resend_at = sqlx::query_scalar::<_, Option<OffsetDateTime>>(
            "SELECT max(resend_at) FROM identity_challenges WHERE phone_digest=$1 AND browser_digest=$2 AND binding=$3",
        ).bind(phone.as_bytes().as_slice()).bind(browser.as_bytes().as_slice()).bind(binding)
            .fetch_one(conn).await.map_err(sql)?;
        Ok(SendInspection::New { resend_at })
    }

    async fn issue_challenge(
        &self,
        tx: &mut TxHandle,
        record: &ChallengeRecord,
        now: OffsetDateTime,
    ) -> Result<ChallengeRecord, DomainError> {
        let conn = writable(&self.0, tx).await?;
        if let Some(row) = sqlx::query("SELECT * FROM identity_challenges WHERE operation_key=$1")
            .bind(record.operation.as_bytes().as_slice())
            .fetch_optional(&mut *conn)
            .await
            .map_err(sql)?
        {
            let original = challenge(row)?;
            return if original.phone == record.phone
                && original.browser == record.browser
                && original.binding == record.binding
            {
                Ok(original)
            } else {
                Err(reused())
            };
        }
        if !live(record, now)
            || record.resend_at <= now
            || find_challenge(conn, record.id).await?.is_some()
        {
            return Err(invalid());
        }
        let (binding, account, restore) = binding_bytes(&record.binding);
        let phone = record.phone.as_bytes().as_slice();
        let browser = record.browser.as_bytes().as_slice();
        let waiting = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM identity_challenges
            WHERE phone_digest=$1 AND browser_digest=$2 AND binding=$3 AND resend_at>$4)",
        )
        .bind(phone)
        .bind(browser)
        .bind(&binding)
        .bind(now)
        .fetch_one(&mut *conn)
        .await
        .map_err(sql)?;
        if waiting {
            return Err(denied());
        }
        sqlx::query("UPDATE identity_challenges SET state='superseded' WHERE phone_digest=$1 AND browser_digest=$2 AND binding=$3 AND state='pending'")
            .bind(phone).bind(browser).bind(&binding).execute(&mut *conn).await.map_err(sql)?;
        let row = sqlx::query("INSERT INTO identity_challenges (id,phone_digest,browser_digest,binding,bound_account,restore_request,otp_digest,expires_at,resend_at,attempts_left,state,operation_key)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,'pending',$11) RETURNING *")
            .bind(record.id.as_uuid()).bind(phone).bind(browser).bind(binding).bind(account).bind(restore)
            .bind(record.digest.as_bytes().as_slice()).bind(record.expires_at).bind(record.resend_at)
            .bind(i64::from(record.attempts_left)).bind(record.operation.as_bytes().as_slice())
            .fetch_one(conn).await.map_err(sql)?;
        challenge(row)
    }

    async fn lock_challenge(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
    ) -> Result<Option<ChallengeRecord>, DomainError> {
        find_challenge(decisive(&self.0, tx).await?, id).await
    }

    async fn record_guess(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
        operation: OperationKey,
        now: OffsetDateTime,
    ) -> Result<(), DomainError> {
        let conn = writable(&self.0, tx).await?;
        let op = operation.as_bytes().as_slice();
        if sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM identity_otp_attempts WHERE challenge_id=$1 AND operation_key=$2)")
            .bind(id.as_uuid()).bind(op).fetch_one(&mut *conn).await.map_err(sql)? {
            return Ok(());
        }
        if !find_challenge(conn, id)
            .await?
            .is_some_and(|record| live(&record, now))
        {
            return Err(denied());
        }
        sqlx::query(
            "INSERT INTO identity_otp_attempts (challenge_id,operation_key) VALUES ($1,$2)",
        )
        .bind(id.as_uuid())
        .bind(op)
        .execute(&mut *conn)
        .await
        .map_err(sql)?;
        sqlx::query("UPDATE identity_challenges SET attempts_left=attempts_left-1 WHERE id=$1")
            .bind(id.as_uuid())
            .execute(conn)
            .await
            .map_err(sql)?;
        Ok(())
    }

    async fn consume_challenge(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
        browser: BindingDigest,
        binding: &OtpBinding,
        now: OffsetDateTime,
    ) -> Result<(), DomainError> {
        let conn = writable(&self.0, tx).await?;
        if !find_challenge(conn, id).await?.is_some_and(|record| {
            live(&record, now) && record.browser == browser && record.binding == *binding
        }) {
            return Err(denied());
        }
        sqlx::query("UPDATE identity_challenges SET state='consumed' WHERE id=$1")
            .bind(id.as_uuid())
            .execute(conn)
            .await
            .map_err(sql)?;
        Ok(())
    }

    async fn reserve_dispatch(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
        slot: ProviderSlot,
        now: OffsetDateTime,
    ) -> Result<bool, DomainError> {
        let conn = writable(&self.0, tx).await?;
        let secondary = slot == ProviderSlot::Secondary;
        if !find_challenge(conn, id)
            .await?
            .is_some_and(|record| live(&record, now))
            || (secondary
                && !matches!(
                    dispatch(conn, id, false).await?,
                    Some(DispatchState::Recorded(
                        SubmissionOutcome::Rejected | SubmissionOutcome::Unavailable
                    ))
                ))
        {
            return Ok(false);
        }
        let changed = sqlx::query("INSERT INTO identity_dispatches (challenge_id,secondary) VALUES ($1,$2) ON CONFLICT DO NOTHING")
            .bind(id.as_uuid()).bind(secondary).execute(conn).await.map_err(sql)?;
        Ok(changed.rows_affected() == 1)
    }

    async fn record_dispatch(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
        slot: ProviderSlot,
        outcome: SubmissionOutcome,
    ) -> Result<(), DomainError> {
        let conn = writable(&self.0, tx).await?;
        let secondary = slot == ProviderSlot::Secondary;
        match dispatch(conn, id, secondary).await? {
            None => return Err(stale()),
            Some(DispatchState::Recorded(prior)) if prior == outcome => return Ok(()),
            Some(DispatchState::Recorded(_)) => return Err(reused()),
            Some(DispatchState::Reserved) => (),
        }
        sqlx::query(
            "UPDATE identity_dispatches SET outcome=$3 WHERE challenge_id=$1 AND secondary=$2",
        )
        .bind(id.as_uuid())
        .bind(secondary)
        .bind(outcome_name(outcome))
        .execute(conn)
        .await
        .map_err(sql)?;
        Ok(())
    }

    async fn dispatch_state(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
        slot: ProviderSlot,
    ) -> Result<Option<DispatchState>, DomainError> {
        dispatch(
            self.0.readable_connection(tx)?,
            id,
            slot == ProviderSlot::Secondary,
        )
        .await
    }

    async fn put_change_proof(
        &self,
        tx: &mut TxHandle,
        proof: &ChangeProof,
    ) -> Result<(), DomainError> {
        let conn = writable(&self.0, tx).await?;
        let (binding, Some(account), _) = binding_bytes(&proof.binding) else {
            return Err(invalid());
        };
        if proof.consumed_at.is_some() {
            return Err(invalid());
        }
        sqlx::query("INSERT INTO identity_change_proofs (id,account_id,binding,expires_at) VALUES ($1,$2,$3,$4)")
            .bind(proof.id.as_bytes().as_slice()).bind(account).bind(binding).bind(proof.expires_at)
            .execute(conn).await.map_err(stale_if_unique)?;
        Ok(())
    }

    async fn lock_change_proof(
        &self,
        tx: &mut TxHandle,
        id: ChangeProofId,
    ) -> Result<Option<ChangeProof>, DomainError> {
        find_proof(decisive(&self.0, tx).await?, id).await
    }

    async fn consume_change_proof(
        &self,
        tx: &mut TxHandle,
        id: ChangeProofId,
        binding: &OtpBinding,
        now: OffsetDateTime,
    ) -> Result<(), DomainError> {
        let result = sqlx::query("UPDATE identity_change_proofs SET consumed_at=$3 WHERE id=$1 AND binding=$2 AND consumed_at IS NULL AND expires_at>$3")
            .bind(id.as_bytes().as_slice()).bind(binding_bytes(binding).0).bind(now)
            .execute(writable(&self.0, tx).await?).await.map_err(sql)?;
        if result.rows_affected() != 1 {
            return Err(denied());
        }
        Ok(())
    }

    async fn invalidate_phone_proofs(
        &self,
        tx: &mut TxHandle,
        id: AccountId,
        phone: PhoneDigest,
    ) -> Result<(), DomainError> {
        let conn = writable(&self.0, tx).await?;
        sqlx::query("UPDATE identity_challenges SET state='superseded' WHERE state='pending' AND (bound_account=$1 OR phone_digest=$2)")
            .bind(id.as_uuid()).bind(phone.as_bytes().as_slice()).execute(&mut *conn).await.map_err(sql)?;
        sqlx::query("DELETE FROM identity_change_proofs WHERE account_id=$1")
            .bind(id.as_uuid())
            .execute(conn)
            .await
            .map_err(sql)?;
        Ok(())
    }
}

#[async_trait::async_trait]
impl SessionRepository for PostgresIdentitySessionRepository {
    async fn insert_session(
        &self,
        tx: &mut TxHandle,
        session: &SessionRecord,
    ) -> Result<(), DomainError> {
        let conn = writable(&self.0, tx).await?;
        let account = active(by_account(conn, session.account).await?)?;
        if session.generation != account.generation
            || session.expires_at <= session.issued_at
            || session.revoked_at.is_some()
        {
            return Err(denied());
        }
        sqlx::query("INSERT INTO identity_sessions (id,account_id,bearer_digest,generation,issued_at,expires_at) VALUES ($1,$2,$3,$4,$5,$6)")
            .bind(session.id.as_uuid()).bind(session.account.as_uuid()).bind(session.digest.as_bytes().as_slice())
            .bind(version(session.generation)?).bind(session.issued_at).bind(session.expires_at)
            .execute(conn).await.map_err(stale_if_unique)?;
        Ok(())
    }

    async fn find_session(
        &self,
        tx: &mut TxHandle,
        digest: SessionDigest,
    ) -> Result<Option<SessionRecord>, DomainError> {
        sqlx::query("SELECT * FROM identity_sessions WHERE bearer_digest=$1")
            .bind(digest.as_bytes().as_slice())
            .fetch_optional(decisive(&self.0, tx).await?)
            .await
            .map_err(sql)?
            .map(|row| {
                Ok(SessionRecord {
                    id: typed::<UserSessionId>(column(&row, "id")?)?,
                    account: typed(column(&row, "account_id")?)?,
                    digest,
                    generation: num(column(&row, "generation")?)?,
                    issued_at: column(&row, "issued_at")?,
                    expires_at: column(&row, "expires_at")?,
                    revoked_at: column(&row, "revoked_at")?,
                })
            })
            .transpose()
    }

    async fn revoke_session(
        &self,
        tx: &mut TxHandle,
        id: UserSessionId,
        now: OffsetDateTime,
    ) -> Result<(), DomainError> {
        sqlx::query(
            "UPDATE identity_sessions SET revoked_at=$2 WHERE id=$1 AND revoked_at IS NULL",
        )
        .bind(id.as_uuid())
        .bind(now)
        .execute(writable(&self.0, tx).await?)
        .await
        .map_err(sql)?;
        Ok(())
    }

    async fn invalidate_sessions(
        &self,
        tx: &mut TxHandle,
        id: AccountId,
        now: OffsetDateTime,
    ) -> Result<(), DomainError> {
        sqlx::query(
            "UPDATE identity_sessions SET revoked_at=$2 WHERE account_id=$1 AND revoked_at IS NULL",
        )
        .bind(id.as_uuid())
        .bind(now)
        .execute(writable(&self.0, tx).await?)
        .await
        .map_err(sql)?;
        Ok(())
    }
}

fn disposition_name(value: OriginDisposition) -> &'static str {
    match value {
        OriginDisposition::Resume => "resume",
        OriginDisposition::Cancel => "cancel",
    }
}

fn origin_take(
    row: &PgRow,
    origin: OperationKey,
    browser: BindingDigest,
) -> Result<OriginTake, DomainError> {
    let disposition = match column::<&str>(row, "disposition")? {
        "resume" => OriginDisposition::Resume,
        "cancel" => OriginDisposition::Cancel,
        _ => return Err(unavailable()),
    };
    Ok(OriginTake {
        record: OriginRecord {
            key: origin,
            browser,
            expires_at: column(row, "expires_at")?,
            selection: column(row, "selection")?,
        },
        disposition,
        action_key: origin,
    })
}

#[async_trait::async_trait]
impl OriginRepository for PostgresOriginRepository {
    async fn put_origin(
        &self,
        tx: &mut TxHandle,
        origin: &OriginRecord,
    ) -> Result<(), DomainError> {
        sqlx::query("INSERT INTO identity_origins (origin_key,browser_digest,expires_at,selection) VALUES ($1,$2,$3,$4)")
            .bind(origin.key.as_bytes().as_slice()).bind(origin.browser.as_bytes().as_slice()).bind(origin.expires_at)
            .bind(&origin.selection).execute(writable(&self.0, tx).await?).await.map_err(stale_if_unique)?;
        Ok(())
    }

    async fn take_origin(
        &self,
        tx: &mut TxHandle,
        origin: OperationKey,
        browser: BindingDigest,
        disposition: OriginDisposition,
        now: OffsetDateTime,
    ) -> Result<OriginTake, DomainError> {
        let conn = writable(&self.0, tx).await?;
        let Some(row) = sqlx::query("SELECT expires_at,disposition FROM identity_origins WHERE origin_key=$1 AND browser_digest=$2")
            .bind(origin.as_bytes().as_slice()).bind(browser.as_bytes().as_slice())
            .fetch_optional(&mut *conn).await.map_err(sql)? else { return Err(denied()); };
        if column::<OffsetDateTime>(&row, "expires_at")? <= now {
            return Err(denied());
        }
        if column::<Option<&str>>(&row, "disposition")?.is_some() {
            return Err(stale());
        }
        let row = sqlx::query("UPDATE identity_origins SET disposition=$2 WHERE origin_key=$1 RETURNING expires_at,selection,disposition")
            .bind(origin.as_bytes().as_slice()).bind(disposition_name(disposition))
            .fetch_one(conn).await.map_err(sql)?;
        origin_take(&row, origin, browser)
    }

    async fn read_disposition(
        &self,
        tx: &mut TxHandle,
        origin: OperationKey,
        browser: BindingDigest,
    ) -> Result<Option<OriginTake>, DomainError> {
        sqlx::query("SELECT expires_at,selection,disposition FROM identity_origins WHERE origin_key=$1 AND browser_digest=$2 AND disposition IS NOT NULL")
            .bind(origin.as_bytes().as_slice()).bind(browser.as_bytes().as_slice())
            .fetch_optional(self.0.readable_connection(tx)?).await.map_err(sql)?.as_ref().map(|row| origin_take(row, origin, browser)).transpose()
    }

    async fn record_resume(
        &self,
        tx: &mut TxHandle,
        origin: OperationKey,
        browser: BindingDigest,
        authority: &ResumeAuthority,
    ) -> Result<(), DomainError> {
        let updated = sqlx::query("UPDATE identity_origins SET resume_account=$3,resume_challenge=$4,resume_operation=$5
            WHERE origin_key=$1 AND browser_digest=$2 AND disposition='resume' AND resume_operation IS NULL")
            .bind(origin.as_bytes().as_slice()).bind(browser.as_bytes().as_slice())
            .bind(authority.account.as_uuid()).bind(authority.challenge.as_uuid()).bind(authority.operation.as_bytes().as_slice())
            .execute(writable(&self.0, tx).await?).await.map_err(stale_if_unique)?;
        if updated.rows_affected() != 1 {
            return Err(stale());
        }
        Ok(())
    }

    async fn read_resume(
        &self,
        tx: &mut TxHandle,
        origin: OperationKey,
        browser: BindingDigest,
    ) -> Result<Option<ResumeAuthority>, DomainError> {
        let row = sqlx::query(
            "SELECT resume_account,resume_challenge,resume_operation FROM identity_origins
            WHERE origin_key=$1 AND browser_digest=$2 AND resume_operation IS NOT NULL",
        )
        .bind(origin.as_bytes().as_slice())
        .bind(browser.as_bytes().as_slice())
        .fetch_optional(self.0.readable_connection(tx)?)
        .await
        .map_err(sql)?;
        row.as_ref()
            .map(|row| {
                Ok(ResumeAuthority {
                    account: AccountId::try_new(column(row, "resume_account")?)
                        .map_err(|_| unavailable())?,
                    challenge: UserChallengeId::try_new(column(row, "resume_challenge")?)
                        .map_err(|_| unavailable())?,
                    operation: OperationKey::new(key(row, "resume_operation")?),
                })
            })
            .transpose()
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "single keyed window and its independent erasure scope"
)]
async fn charge_window(
    conn: &mut PgConnection,
    verify: bool,
    network: bool,
    scope: &[u8],
    phone_subject: Option<PhoneDigest>,
    now: OffsetDateTime,
    end: OffsetDateTime,
    limit: NonZeroU32,
) -> Result<Option<OffsetDateTime>, DomainError> {
    let prior = sqlx::query_as::<_, (i64, OffsetDateTime)>("SELECT count,window_end FROM identity_rate_windows WHERE verify=$1 AND network=$2 AND scope_key=$3")
        .bind(verify).bind(network).bind(scope).fetch_optional(&mut *conn).await.map_err(sql)?;
    let (count, window_end) = prior
        .filter(|(_, old_end)| *old_end > now)
        .unwrap_or((0, end));
    sqlx::query("INSERT INTO identity_rate_windows (verify,network,scope_key,window_end,count,phone_subject) VALUES ($1,$2,$3,$4,$5,$6)
        ON CONFLICT (verify,network,scope_key) DO UPDATE SET window_end=EXCLUDED.window_end,count=EXCLUDED.count,phone_subject=EXCLUDED.phone_subject")
        .bind(verify).bind(network).bind(scope).bind(window_end).bind((count + 1).min(i64::from(u32::MAX)))
        .bind(phone_subject.as_ref().map(|key| key.as_bytes().as_slice()))
        .execute(conn).await.map_err(sql)?;
    Ok((count >= i64::from(limit.get())).then_some(window_end))
}

#[async_trait::async_trait]
impl RateLimiter for PostgresIdentityRateLimiter {
    async fn charge_pair(
        &self,
        tx: &mut TxHandle,
        charge: &RateCharge,
    ) -> Result<RateDecision, DomainError> {
        let conn = writable(&self.0, tx).await?;
        let end = charge
            .now
            .checked_add(charge.policy.window)
            .filter(|end| *end > charge.now)
            .ok_or_else(invalid)?;
        let verify = charge.purpose == RatePurpose::Verify;
        let phone = charge_window(
            conn,
            verify,
            false,
            charge.phone.as_bytes(),
            Some(charge.subject),
            charge.now,
            end,
            charge.policy.phone_limit,
        )
        .await?;
        let network = charge_window(
            conn,
            verify,
            true,
            charge.network.as_bytes(),
            None,
            charge.now,
            end,
            charge.policy.network_limit,
        )
        .await?;
        Ok(phone
            .into_iter()
            .chain(network)
            .max()
            .map_or(RateDecision::Allowed, RateDecision::WaitUntil))
    }
}

#[async_trait::async_trait]
impl IdentityAuditRepository for PostgresIdentityAuditRepository {
    async fn append(
        &self,
        tx: &mut TxHandle,
        key: OperationKey,
        event: &IdentityAuditEvent,
    ) -> Result<(), DomainError> {
        let conn = writable(&self.0, tx).await?;
        let (actor, case, reason, request, occurred_at) = match event {
            IdentityAuditEvent::AssistedPhoneChange {
                actor,
                case,
                reason,
                occurred_at,
            } => (
                Some(actor.as_uuid()),
                Some(case.as_bytes().as_slice()),
                Some(reason_name(*reason)),
                None,
                *occurred_at,
            ),
            IdentityAuditEvent::IdentityErased {
                request,
                occurred_at,
            } => (None, None, None, Some(request.as_uuid()), *occurred_at),
        };
        let key = key.as_bytes().as_slice();
        let inserted = sqlx::query("INSERT INTO identity_audit (event_key,actor_id,case_key,reason,request_id,occurred_at) VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT (event_key) DO NOTHING")
            .bind(key).bind(actor).bind(case).bind(reason).bind(request).bind(occurred_at)
            .execute(&mut *conn).await.map_err(sql)?;
        if inserted.rows_affected() == 1 {
            return Ok(());
        }
        let same = sqlx::query_scalar::<_, bool>("SELECT actor_id IS NOT DISTINCT FROM $2 AND case_key IS NOT DISTINCT FROM $3
            AND reason IS NOT DISTINCT FROM $4 AND request_id IS NOT DISTINCT FROM $5 AND occurred_at=$6 FROM identity_audit WHERE event_key=$1")
            .bind(key).bind(actor).bind(case).bind(reason).bind(request).bind(occurred_at).fetch_one(conn).await.map_err(sql)?;
        if same { Ok(()) } else { Err(reused()) }
    }
}

#[async_trait::async_trait]
impl AnalyticsRepository for PostgresAnalyticsRepository {
    async fn record(
        &self,
        tx: &mut TxHandle,
        key: OperationKey,
        occurred_at: OffsetDateTime,
        event: &AnalyticsEvent,
    ) -> Result<(), DomainError> {
        let conn = writable(&self.0, tx).await?;
        let (account, name, origin, provider, reason, new_account, disclosed) = match event {
            AnalyticsEvent::AuthPromptShown { origin } => (
                None,
                "auth_prompt_shown",
                Some(origin_name(*origin)),
                None,
                None,
                None,
                None,
            ),
            AnalyticsEvent::AuthCodeSent { provider } => (
                None,
                "auth_code_sent",
                None,
                Some(slot_name(*provider)),
                None,
                None,
                None,
            ),
            AnalyticsEvent::AuthCodeFailed { provider, reason } => (
                None,
                "auth_code_failed",
                None,
                Some(slot_name(*provider)),
                Some(failure_name(*reason)),
                None,
                None,
            ),
            AnalyticsEvent::AuthCompleted {
                account,
                origin,
                new_account,
            } => (
                Some(account.as_uuid()),
                "auth_completed",
                Some(origin_name(*origin)),
                None,
                None,
                Some(*new_account),
                None,
            ),
            AnalyticsEvent::AuthCancelled { origin } => (
                None,
                "auth_cancelled",
                Some(origin_name(*origin)),
                None,
                None,
                None,
                None,
            ),
            AnalyticsEvent::AccountDeletionRequested { account, disclosed } => (
                Some(account.as_uuid()),
                "account_deletion_requested",
                None,
                None,
                None,
                None,
                Some(version(disclosed.0)?),
            ),
            AnalyticsEvent::AccountRestored { account } => (
                Some(account.as_uuid()),
                "account_restored",
                None,
                None,
                None,
                None,
                None,
            ),
            AnalyticsEvent::AccountDeletedFinal { account } => (
                Some(account.as_uuid()),
                "account_deleted_final",
                None,
                None,
                None,
                None,
                None,
            ),
        };
        let key = key.as_bytes().as_slice();
        let inserted = sqlx::query("INSERT INTO identity_analytics (event_key,account_id,event_name,origin,provider,reason,new_account,disclosed,occurred_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT (event_key) DO NOTHING")
            .bind(key).bind(account).bind(name).bind(origin).bind(provider).bind(reason).bind(new_account).bind(disclosed).bind(occurred_at)
            .execute(&mut *conn).await.map_err(sql)?;
        if inserted.rows_affected() == 1 {
            return Ok(());
        }
        // Duplicate event keys replay idempotently for the same committed fact; the
        // timestamp is relay metadata, not part of the compared payload.
        let same = sqlx::query_scalar::<_, bool>("SELECT account_id IS NOT DISTINCT FROM $2 AND event_name=$3 AND origin IS NOT DISTINCT FROM $4
            AND provider IS NOT DISTINCT FROM $5 AND reason IS NOT DISTINCT FROM $6 AND new_account IS NOT DISTINCT FROM $7 AND disclosed IS NOT DISTINCT FROM $8 FROM identity_analytics WHERE event_key=$1")
            .bind(key).bind(account).bind(name).bind(origin).bind(provider).bind(reason).bind(new_account).bind(disclosed)
            .fetch_one(&mut *conn).await.map_err(sql)?;
        if same { Ok(()) } else { Err(reused()) }
    }

    async fn scan(
        &self,
        tx: &mut TxHandle,
        after: Option<(OffsetDateTime, OperationKey)>,
        limit: NonZeroU32,
    ) -> Result<Vec<CommittedAnalytics>, DomainError> {
        let after_at = after.map(|(at, _)| at);
        let after_key = after.map(|(_, key)| *key.as_bytes());
        let rows = sqlx::query(
            "SELECT event_key, occurred_at, event_name, origin, provider, reason, new_account, disclosed, account_id
             FROM identity_analytics
             WHERE ($1::timestamptz IS NULL OR (occurred_at, event_key) > ($1, $2::bytea))
             ORDER BY occurred_at, event_key LIMIT $3",
        )
        .bind(after_at)
        .bind(after_key.as_ref().map(|bytes| &bytes[..]))
        .bind(i64::from(limit.get()))
        .fetch_all(self.0.readable_connection(tx)?)
        .await
        .map_err(sql)?;
        rows.into_iter().map(committed_analytics).collect()
    }
}
