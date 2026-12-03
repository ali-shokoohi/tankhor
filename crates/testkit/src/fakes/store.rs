use std::collections::BTreeMap;
use std::sync::{Arc, Mutex as SyncMutex, RwLock};

use tokio::sync::{Mutex, OwnedMutexGuard};

use kernel::error::DomainError;
use kernel::ports::unit_of_work::{StoreId, TxHandle};

/// Transactional working-set snapshot shared by all in-memory fake repositories.
#[derive(Clone, Debug, Default)]
pub struct FakeState {
    pub identity: super::identity::IdentityState,
    pub(crate) restore_dispositions: BTreeMap<
        [u8; 16],
        (
            admin::ports::admin_repository::RestoreClaim,
            kernel::ids::AuditId,
            admin::domain::admin_state::SecurityEpoch,
            Option<time::OffsetDateTime>,
        ),
    >,
    pub(crate) provider_attempts: BTreeMap<
        (
            kernel::ids::ChallengeId,
            admin::ports::otp_challenge_repository::ProviderSlot,
        ),
        super::otp_challenge_repository::Attempt,
    >,
    pub otp_intents:
        BTreeMap<kernel::ids::ChallengeId, admin::ports::otp_challenge_repository::OtpIntent>,
    pub rate_limits: BTreeMap<
        admin::ports::rate_limit_repository::RateLimitKey,
        super::rate_limit_repository::RateLimitBucket,
    >,
    pub admin_otps: BTreeMap<kernel::ids::ChallengeId, admin::domain::otp_state::OtpState>,
    pub otp_submissions: BTreeMap<
        kernel::ids::ChallengeId,
        admin::ports::otp_challenge_repository::SubmissionCategory,
    >,
    pub otp_heads: BTreeMap<kernel::ids::ChallengeId, kernel::ids::ChallengeId>,
    pub admin_sessions: BTreeMap<[u8; 32], admin::ports::session_store::SessionRecord>,
    pub admin_pending: BTreeMap<[u8; 32], admin::ports::session_store::PendingRecord>,
    pub admin_credentials: BTreeMap<
        kernel::ids::CredentialId,
        admin::ports::admin_credential_repository::CredentialRecord,
    >,
    pub admins: BTreeMap<kernel::ids::AdminId, admin::domain::admin_state::AdminState>,
    pub admin_identities: BTreeMap<[u8; 32], kernel::ids::AdminId>,
    pub audit_entries: BTreeMap<kernel::ids::AuditId, admin::domain::audit::AuditEntry>,
    /// Legacy persisted rows for read-model contract fixtures; never an append input.
    pub historical_audit_entries:
        BTreeMap<kernel::ids::AuditId, admin::domain::audit::AuditReadEntry>,
    pub settings: BTreeMap<
        admin::domain::settings::SettingKey,
        admin::ports::settings_repository::SettingRecord,
    >,
    pub setting_history: BTreeMap<
        admin::domain::settings::SettingKey,
        Vec<admin::ports::settings_repository::SettingVersion>,
    >,
    pub flags: BTreeMap<admin::domain::flag::FlagKey, admin::ports::flag_repository::FlagRecord>,
    pub flag_history:
        BTreeMap<admin::domain::flag::FlagKey, Vec<admin::ports::flag_repository::FlagVersion>>,
    pub changes: BTreeMap<kernel::ids::ChangeId, admin::domain::change_revision::ChangeDraft>,
    pub previews: BTreeMap<kernel::ids::PreviewId, admin::domain::change_preview::PreviewReport>,
    pub approvals: BTreeMap<kernel::ids::ApprovalId, admin::domain::change_approval::Approval>,
    pub publications:
        BTreeMap<kernel::ids::PublicationId, admin::domain::publication::PublicationRequest>,
    pub scratch: BTreeMap<String, String>,
    pub repositories_scratch: BTreeMap<String, BTreeMap<String, String>>,
    pub health_ready: bool,
}

/// Active serialized transaction payload stored inside an opaque `TxHandle`.
pub(crate) struct FakeTxPayload {
    pub(crate) working: FakeState,
    pub(crate) _tx_guard: OwnedMutexGuard<()>,
}

/// Shared serialized in-memory store backing `FakeUnitOfWork` and all fake repositories.
#[derive(Clone)]
pub struct FakeStore {
    store_id: StoreId,
    committed: Arc<RwLock<FakeState>>,
    tx_lock: Arc<Mutex<()>>,
    identity_fault: Arc<SyncMutex<Option<super::identity::IdentityWrite>>>,
}

impl std::fmt::Debug for FakeStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeStore")
            .field("store_id", &self.store_id)
            .finish_non_exhaustive()
    }
}

impl Default for FakeStore {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeStore {
    #[must_use]
    pub fn new() -> Self {
        Self {
            store_id: StoreId::new(),
            committed: Arc::new(RwLock::new(FakeState::default())),
            tx_lock: Arc::new(Mutex::new(())),
            identity_fault: Arc::new(SyncMutex::new(None)),
        }
    }

    #[must_use]
    pub const fn store_id(&self) -> StoreId {
        self.store_id
    }

    pub(crate) async fn acquire_tx_guard(&self) -> OwnedMutexGuard<()> {
        Arc::clone(&self.tx_lock).lock_owned().await
    }

    /// Reads the currently committed snapshot outside any open transaction.
    #[must_use]
    pub fn try_read_committed(&self) -> Option<FakeState> {
        self.committed.read().ok().map(|guard| guard.clone())
    }

    /// Replaces or mutates committed state directly for test seeding outside transactions.
    pub fn seed<F>(&self, f: F)
    where
        F: FnOnce(&mut FakeState),
    {
        if let Ok(mut guard) = self.committed.write() {
            f(&mut guard);
        }
    }

    pub(crate) fn replace_committed(&self, next: FakeState) {
        if let Ok(mut guard) = self.committed.write() {
            *guard = next;
        }
    }

    /// Executes a read closure against the transaction's isolated working state.
    ///
    /// # Errors
    ///
    /// Propagates handle validation errors (`ForeignTransactionHandle`, `FinishedTransactionHandle`)
    /// or errors returned by `f`.
    pub fn with_read<R, F>(&self, tx: &mut TxHandle, f: F) -> Result<R, DomainError>
    where
        F: FnOnce(&FakeState) -> Result<R, DomainError>,
    {
        let payload = tx.downcast_ref::<FakeTxPayload>(self.store_id)?;
        f(&payload.working)
    }

    /// Executes a write closure against the transaction's isolated working state after verifying
    /// `ReadWrite` transaction mode.
    ///
    /// # Errors
    ///
    /// Propagates handle validation errors (`ReadOnlyTransaction`, `ForeignTransactionHandle`,
    /// `FinishedTransactionHandle`) or errors returned by `f`.
    pub fn with_write<R, F>(&self, tx: &mut TxHandle, f: F) -> Result<R, DomainError>
    where
        F: FnOnce(&mut FakeState) -> Result<R, DomainError>,
    {
        tx.require_writable()?;
        let payload = tx.downcast_mut::<FakeTxPayload>(self.store_id)?;
        f(&mut payload.working)
    }

    /// Fail the next matching identity mutation, even if its transaction rolls back.
    ///
    /// # Panics
    /// Panics if the fault configuration mutex is poisoned.
    pub fn fail_identity_write(&self, operation: super::identity::IdentityWrite) {
        *self
            .identity_fault
            .lock()
            .expect("identity fault mutex poisoned") = Some(operation);
    }

    pub(crate) fn with_identity_write<R>(
        &self,
        tx: &mut TxHandle,
        operation: super::identity::IdentityWrite,
        mutate: impl FnOnce(&mut super::identity::IdentityState) -> Result<R, DomainError>,
    ) -> Result<R, DomainError> {
        self.with_write(tx, |state| {
            let mut fault = self
                .identity_fault
                .lock()
                .expect("identity fault mutex poisoned");
            if *fault == Some(operation) {
                *fault = None;
                return Err(DomainError::unavailable(
                    kernel::error::ErrorCode::PrerequisiteUnavailable,
                ));
            }
            drop(fault);
            mutate(&mut state.identity)
        })
    }
}
