//! Authorized, read-only search over sanitized append-only audit entries.

use crate::{
    domain::{
        audit::{Actor, AuditAction, AuditReadEntry, AuditReadMetadata, ReasonCode, Subject},
        audit_query::{AuditQuery, KeysetCursor},
        auth_state::BindingDigest,
    },
    ports::{
        admin_repository::AdminRepository,
        audit_repository::{AuditCursor, AuditFilter, AuditRepository},
        session_store::SessionStore,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::AuditId,
    ports::{
        clock::Clock,
        unit_of_work::{TransactionMode, UnitOfWork},
    },
};
use time::OffsetDateTime;

#[derive(Debug, Clone)]
pub struct SearchAuditInput {
    pub actor: BindingDigest,
    pub filter_actor: Option<Actor>,
    pub action: Option<AuditAction>,
    pub subject: Option<Subject>,
    pub from: Option<OffsetDateTime>,
    pub until: Option<OffsetDateTime>,
    pub cursor: Option<String>,
    pub limit: u16,
}

/// Owned safe projection; no persistence rows, request data, or secret material.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditSummary {
    pub id: AuditId,
    pub event_key: AuditId,
    pub actor: Actor,
    pub action: AuditAction,
    pub subject: Subject,
    pub occurred_at: OffsetDateTime,
    pub reason: ReasonCode,
    pub metadata: AuditReadMetadata,
    pub cursor: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditSearch {
    pub entries: Vec<AuditSummary>,
    pub next: Option<String>,
}

pub struct SearchAudit<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub admins: &'a dyn AdminRepository,
    pub sessions: &'a dyn SessionStore,
    pub audits: &'a dyn AuditRepository,
    pub clock: &'a dyn Clock,
}

impl SearchAudit<'_> {
    /// # Errors
    /// Rejects malformed filters/cursors, inactive or incomplete current access, and storage errors.
    pub async fn execute(&self, input: SearchAuditInput) -> Result<AuditSearch, DomainError> {
        let after = input
            .cursor
            .as_deref()
            .map(KeysetCursor::parse)
            .transpose()?;
        let query = AuditQuery::new(
            input.filter_actor,
            input.action,
            input.subject,
            input.from,
            input.until,
            after,
            input.limit,
        )?;
        let filter = AuditFilter::new(
            query.actor(),
            query.action(),
            query.subject(),
            query.from(),
            query.until(),
        )?;
        let query = crate::ports::audit_repository::AuditQuery::new(
            filter,
            query.after().map(|cursor| AuditCursor {
                occurred_at: cursor.occurred_at(),
                id: cursor.id(),
            }),
            query.limit(),
        )?;

        let mut tx = self.uow.begin(TransactionMode::ReadOnly).await?;
        let result = async {
            let session = self
                .sessions
                .lookup(&mut tx, input.actor)
                .await?
                .ok_or_else(denied)?;
            let admin = self
                .admins
                .get(&mut tx, session.admin_id())
                .await?
                .ok_or_else(denied)?;
            session.check_access(&admin, self.clock.now().await?)?;
            self.audits.search(&mut tx, query).await
        }
        .await;
        match result {
            Ok(page) => {
                self.uow.commit(tx).await?;
                Ok(AuditSearch {
                    entries: page.entries.iter().map(summary).collect(),
                    next: page
                        .next
                        .map(|cursor| KeysetCursor::new(cursor.occurred_at, cursor.id).to_string()),
                })
            }
            Err(error) => {
                self.uow.rollback(tx).await?;
                Err(error)
            }
        }
    }
}

fn summary(entry: &AuditReadEntry) -> AuditSummary {
    let cursor = KeysetCursor::new(entry.occurred_at(), entry.id()).to_string();
    AuditSummary {
        id: entry.id(),
        event_key: entry.event_key(),
        actor: entry.actor(),
        action: entry.action(),
        subject: entry.subject(),
        occurred_at: entry.occurred_at(),
        reason: entry.reason(),
        metadata: entry.metadata().clone(),
        cursor,
    }
}

fn denied() -> DomainError {
    DomainError::unauthorised(ErrorCode::AuthenticationRequired)
}
