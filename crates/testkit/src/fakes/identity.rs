//! Deterministic identity adapters for disposable fixtures. Never used by a release.

use std::collections::{BTreeMap, BTreeSet, VecDeque, btree_map::Entry};
use std::net::IpAddr;
use std::num::NonZeroU32;
use std::sync::Mutex;

use identity::ports::{
    AccountRecord, AccountRepository, AccountState, AnalyticsEvent, AnalyticsRepository, Bearer,
    BindingDigest, ChallengeRecord, ChallengeState, ChangeProof, ChangeProofId, CommittedAnalytics,
    DispatchState, DueDeletion, EncryptedPhone, FrozenDeletion, IdentityAuditEvent,
    IdentityAuditRepository, IdentityCrypto, NetworkRateKey, OperationKey, OriginClaims,
    OriginDisposition, OriginRecord, OriginRepository, OriginTake, OtpBinding, OtpCode, OtpDigest,
    OtpRepository, PhoneDigest, PhoneNumber, PhoneRateKey, PhoneRecord, Preferences, ProviderSlot,
    RateCharge, RateDecision, RateLimiter, RatePurpose, ResumeAuthority, ReviewedApproval,
    ReviewedApprovalId, SendInspection, SessionDigest, SessionRecord, SessionRepository,
    SignedOrigin, SmsSender, SubmissionOutcome, UserOtpSms,
};
use kernel::error::{DomainError, ErrorCode};
use kernel::ids::{AccountId, DeletionRequestId, UserChallengeId, UserSessionId};
use kernel::ports::unit_of_work::TxHandle;
use time::OffsetDateTime;

use super::store::FakeStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityWrite {
    ResolveAccount,
    Preferences,
    Rebind,
    Approval,
    ConsumeApproval,
    FreezeDeletion,
    Restore,
    Scrub,
    IssueChallenge,
    Guess,
    ConsumeChallenge,
    ReserveDispatch,
    RecordDispatch,
    ChangeProof,
    ConsumeChangeProof,
    InvalidateProofs,
    InsertSession,
    RevokeSession,
    InvalidateSessions,
    PutOrigin,
    TakeOrigin,
    Charge,
    Audit,
    Analytics,
}

#[derive(Default, Debug, Clone)]
pub struct IdentityState {
    pub accounts: BTreeMap<AccountId, AccountRecord>,
    pub approvals: BTreeMap<ReviewedApprovalId, ReviewedApproval>,
    pub pending: BTreeMap<DeletionRequestId, FrozenDeletion>,
    pub erased: BTreeSet<DeletionRequestId>,
    deletion_operations: BTreeSet<OperationKey>,
    deletion_ids: BTreeSet<DeletionRequestId>,
    pub challenges: BTreeMap<UserChallengeId, ChallengeRecord>,
    challenge_requests: BTreeMap<OperationKey, ChallengeRecord>,
    guesses: BTreeSet<(UserChallengeId, OperationKey)>,
    dispatches: BTreeMap<(UserChallengeId, bool), DispatchState>,
    pub proofs: BTreeMap<ChangeProofId, ChangeProof>,
    pub sessions: BTreeMap<SessionDigest, SessionRecord>,
    pub origins: BTreeMap<OperationKey, OriginRecord>,
    pub dispositions: BTreeMap<OperationKey, OriginTake>,
    resume_authorities: BTreeMap<OperationKey, ResumeAuthority>,
    rate_buckets: BTreeMap<(bool, bool, [u8; 32]), Bucket>,
    phone_rate_subjects: BTreeMap<PhoneRateKey, PhoneDigest>,
    pub audit: BTreeMap<OperationKey, IdentityAuditEvent>,
    pub analytics: BTreeMap<OperationKey, AnalyticsEvent>,
    /// Durably-ordered companions of `analytics`; the real table orders relay scans by
    /// `(occurred_at, event_key)` and the fake mirrors that ordering contract.
    pub analytics_times: BTreeMap<OperationKey, time::OffsetDateTime>,
}

fn conflict() -> DomainError {
    DomainError::conflict(ErrorCode::StaleRevision)
}

fn idempotency_conflict() -> DomainError {
    DomainError::conflict(ErrorCode::IdempotencyConflict)
}

fn denied() -> DomainError {
    DomainError::unauthorised(ErrorCode::AuthenticationRequired)
}

fn invalid() -> DomainError {
    DomainError::validation(ErrorCode::InvalidValue)
}

fn advance(version: u64) -> Result<u64, DomainError> {
    version.checked_add(1).ok_or_else(invalid)
}

fn insert_unique<K: Ord, V>(
    store: &mut BTreeMap<K, V>,
    key: K,
    value: V,
) -> Result<(), DomainError> {
    let Entry::Vacant(entry) = store.entry(key) else {
        return Err(conflict());
    };
    entry.insert(value);
    Ok(())
}

macro_rules! repository {
    ($($adapter:ident),+ $(,)?) => {$(
        #[derive(Clone, Debug)]
        pub struct $adapter(FakeStore);

        impl $adapter {
            #[must_use]
            pub const fn new(store: FakeStore) -> Self {
                Self(store)
            }
        }
    )+};
}

repository!(
    FakeAccountRepository,
    FakeOtpRepository,
    FakeSessionRepository,
    FakeOriginRepository,
    FakeRateLimiter,
    FakeIdentityAuditRepository,
    FakeAnalyticsRepository
);

impl IdentityState {
    fn by_phone(&self, digest: PhoneDigest) -> Option<&AccountRecord> {
        self.accounts
            .values()
            .find(|account| account.phone.digest == digest)
    }

    fn active(&mut self, id: AccountId) -> Result<&mut AccountRecord, DomainError> {
        self.accounts
            .get_mut(&id)
            .filter(|a| a.state == AccountState::Active)
            .ok_or_else(denied)
    }

    fn pending_account(&self, request: DeletionRequestId) -> Option<&FrozenDeletion> {
        self.pending.get(&request).filter(|terms| {
            self.accounts
                .get(&terms.account)
                .is_some_and(|a| a.state == AccountState::PendingDeletion(request))
        })
    }

    fn erase(&mut self, account: AccountId, request: DeletionRequestId, phone: PhoneDigest) {
        self.accounts.remove(&account);
        self.pending.remove(&request);
        self.sessions
            .retain(|_, session| session.account != account);
        self.approvals
            .retain(|_, approval| approval.scope.account != account);
        self.rate_buckets.retain(|(_, network, key), _| {
            *network || self.phone_rate_subjects.get(&PhoneRateKey::new(*key)) != Some(&phone)
        });
        self.phone_rate_subjects
            .retain(|_, subject| *subject != phone);
        self.proofs
            .retain(|_, proof| !bound_to(&proof.binding, account));
        let (challenges, browsers): (BTreeSet<_>, BTreeSet<_>) = self
            .challenges
            .values()
            .filter(|c| c.phone == phone || bound_to(&c.binding, account))
            .map(|c| (c.id, c.browser))
            .unzip();
        self.challenges.retain(|id, _| !challenges.contains(id));
        self.challenge_requests
            .retain(|_, c| !challenges.contains(&c.id));
        self.guesses.retain(|(id, _)| !challenges.contains(id));
        self.dispatches
            .retain(|(id, _), _| !challenges.contains(id));
        self.origins.retain(|key, o| {
            !browsers.contains(&o.browser)
                && self
                    .resume_authorities
                    .get(key)
                    .is_none_or(|resume| resume.account != account)
        });
        self.dispositions
            .retain(|key, _| self.origins.contains_key(key));
        self.resume_authorities
            .retain(|key, _| self.origins.contains_key(key));
        self.erased.insert(request);
    }
}

#[async_trait::async_trait]
impl AccountRepository for FakeAccountRepository {
    async fn lock_phone(
        &self,
        tx: &mut TxHandle,
        phone: PhoneDigest,
    ) -> Result<Option<AccountRecord>, DomainError> {
        self.0
            .with_read(tx, |s| Ok(s.identity.by_phone(phone).cloned()))
    }

    async fn resolve_verified_phone(
        &self,
        tx: &mut TxHandle,
        candidate: &AccountRecord,
    ) -> Result<AccountRecord, DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::ResolveAccount, |s| {
                if let Some(found) = s.by_phone(candidate.phone.digest) {
                    return if found.state == AccountState::Active {
                        Ok(found.clone())
                    } else {
                        Err(denied())
                    };
                }
                if candidate.state != AccountState::Active {
                    return Err(invalid());
                }
                insert_unique(&mut s.accounts, candidate.id, candidate.clone())?;
                Ok(candidate.clone())
            })
    }

    async fn lock_account(
        &self,
        tx: &mut TxHandle,
        account: AccountId,
    ) -> Result<Option<AccountRecord>, DomainError> {
        self.0
            .with_read(tx, |s| Ok(s.identity.accounts.get(&account).cloned()))
    }

    async fn update_preferences(
        &self,
        tx: &mut TxHandle,
        account: AccountId,
        expected_version: u64,
        preferences: Preferences,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::Preferences, |s| {
                let a = s.active(account)?;
                if a.version != expected_version {
                    return Err(conflict());
                }
                a.version = advance(a.version)?;
                a.preferences = preferences;
                Ok(())
            })
    }

    async fn rebind_phone(
        &self,
        tx: &mut TxHandle,
        account: AccountId,
        expected_phone_version: u64,
        replacement: &PhoneRecord,
    ) -> Result<(), DomainError> {
        self.0.with_identity_write(tx, IdentityWrite::Rebind, |s| {
            if s.by_phone(replacement.digest).is_some() {
                return Err(conflict());
            }
            let a = s.active(account)?;
            if a.phone_version != expected_phone_version {
                return Err(conflict());
            }
            let next_phone_version = advance(a.phone_version)?;
            a.version = advance(a.version)?;
            a.phone_version = next_phone_version;
            a.phone.clone_from(replacement);
            Ok(())
        })
    }

    async fn put_approval(
        &self,
        tx: &mut TxHandle,
        approval: &ReviewedApproval,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::Approval, |s| {
                let a = s.active(approval.scope.account)?;
                let expected_version = a.phone_version;
                let proof = s.proofs.get(&approval.proof).ok_or_else(denied)?;
                if approval.consumed_at.is_some()
                    || proof.consumed_at.is_some()
                    || approval.scope.phone_version != expected_version
                    || proof.expires_at < approval.expires_at
                    || proof.binding
                        != (OtpBinding::ReviewedReplacement {
                            case: approval.case,
                            scope: approval.scope,
                        })
                {
                    return Err(denied());
                }
                insert_unique(&mut s.approvals, approval.id, *approval)
            })
    }

    async fn lock_approval(
        &self,
        tx: &mut TxHandle,
        approval: ReviewedApprovalId,
    ) -> Result<Option<ReviewedApproval>, DomainError> {
        self.0
            .with_read(tx, |s| Ok(s.identity.approvals.get(&approval).copied()))
    }

    async fn consume_approval(
        &self,
        tx: &mut TxHandle,
        approval: ReviewedApprovalId,
        now: OffsetDateTime,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::ConsumeApproval, |s| {
                let a = s
                    .approvals
                    .get_mut(&approval)
                    .filter(|a| a.consumed_at.is_none() && now < a.expires_at)
                    .ok_or_else(denied)?;
                a.consumed_at = Some(now);
                Ok(())
            })
    }

    async fn freeze_deletion(
        &self,
        tx: &mut TxHandle,
        request: &FrozenDeletion,
        expected_version: u64,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::FreezeDeletion, |s| {
                if request.deadline <= request.accepted_at {
                    return Err(invalid());
                }
                if s.deletion_ids.contains(&request.id)
                    || s.deletion_operations.contains(&request.operation)
                {
                    return Err(idempotency_conflict());
                }
                let a = s.active(request.account)?;
                if a.version != expected_version {
                    return Err(conflict());
                }
                let generation = advance(a.generation)?;
                a.version = advance(a.version)?;
                a.generation = generation;
                a.state = AccountState::PendingDeletion(request.id);
                s.pending.insert(request.id, request.clone());
                s.deletion_operations.insert(request.operation);
                s.deletion_ids.insert(request.id);
                Ok(())
            })
    }

    async fn lock_pending_deletion(
        &self,
        tx: &mut TxHandle,
        request: DeletionRequestId,
    ) -> Result<Option<FrozenDeletion>, DomainError> {
        self.0
            .with_read(tx, |s| Ok(s.identity.pending_account(request).cloned()))
    }

    async fn restore_account(
        &self,
        tx: &mut TxHandle,
        request: DeletionRequestId,
        now: OffsetDateTime,
    ) -> Result<AccountRecord, DomainError> {
        self.0.with_identity_write(tx, IdentityWrite::Restore, |s| {
            let terms = s
                .pending_account(request)
                .filter(|r| now < r.deadline)
                .ok_or_else(denied)?;
            let account = terms.account;
            let a = s.accounts.get_mut(&account).ok_or_else(denied)?;
            a.version = advance(a.version)?;
            a.state = AccountState::Active;
            s.pending.remove(&request);
            Ok(a.clone())
        })
    }

    async fn scan_due(
        &self,
        tx: &mut TxHandle,
        after: Option<DueDeletion>,
        now: OffsetDateTime,
        limit: NonZeroU32,
    ) -> Result<Vec<DueDeletion>, DomainError> {
        self.0.with_read(tx, |s| {
            let mut due: Vec<_> = s
                .identity
                .pending
                .values()
                .filter(|r| {
                    r.deadline <= now
                        && after.is_none_or(|cursor| {
                            (r.deadline, r.id) > (cursor.deadline, cursor.request)
                        })
                })
                .map(|r| DueDeletion {
                    deadline: r.deadline,
                    request: r.id,
                })
                .collect();
            due.sort_unstable_by_key(|r| (r.deadline, r.request));
            due.truncate(limit.get() as usize);
            Ok(due)
        })
    }

    async fn scrub_identity(
        &self,
        tx: &mut TxHandle,
        request: DeletionRequestId,
        now: OffsetDateTime,
    ) -> Result<bool, DomainError> {
        self.0.with_identity_write(tx, IdentityWrite::Scrub, |s| {
            let Some(terms) = s.pending_account(request).filter(|r| r.deadline <= now) else {
                return Ok(false);
            };
            let account = terms.account;
            let phone = s.accounts.get(&account).ok_or_else(denied)?.phone.digest;
            s.erase(account, request, phone);
            Ok(true)
        })
    }
}

fn bound_to(binding: &OtpBinding, account: AccountId) -> bool {
    match binding {
        OtpBinding::OldPhone(scope)
        | OtpBinding::NewPhone(scope)
        | OtpBinding::ReviewedReplacement { scope, .. } => scope.account == account,
        OtpBinding::SignIn | OtpBinding::PendingRestore(_) => false,
    }
}

fn live(challenge: &ChallengeRecord, now: OffsetDateTime) -> bool {
    challenge.state == ChallengeState::Pending
        && now < challenge.expires_at
        && challenge.attempts_left > 0
}

#[async_trait::async_trait]
impl OtpRepository for FakeOtpRepository {
    async fn inspect_send(
        &self,
        tx: &mut TxHandle,
        operation: OperationKey,
        phone: PhoneDigest,
        browser: BindingDigest,
        binding: &OtpBinding,
    ) -> Result<SendInspection, DomainError> {
        tx.require_writable()?;
        self.0.with_read(tx, |state| {
            let same_flow = |record: &ChallengeRecord| {
                record.phone == phone && record.browser == browser && record.binding == *binding
            };
            if let Some(original) = state.identity.challenge_requests.get(&operation) {
                if !same_flow(original) {
                    return Err(idempotency_conflict());
                }
                return state
                    .identity
                    .challenges
                    .get(&original.id)
                    .cloned()
                    .map(|record| SendInspection::Existing(Box::new(record)))
                    .ok_or_else(conflict);
            }
            Ok(SendInspection::New {
                resend_at: state
                    .identity
                    .challenges
                    .values()
                    .filter(|record| same_flow(record))
                    .map(|record| record.resend_at)
                    .max(),
            })
        })
    }

    async fn issue_challenge(
        &self,
        tx: &mut TxHandle,
        record: &ChallengeRecord,
        now: OffsetDateTime,
    ) -> Result<ChallengeRecord, DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::IssueChallenge, |state| {
                if let Some(original) = state.challenge_requests.get(&record.operation) {
                    if original.phone != record.phone
                        || original.browser != record.browser
                        || original.binding != record.binding
                    {
                        return Err(idempotency_conflict());
                    }
                    return state
                        .challenges
                        .get(&original.id)
                        .cloned()
                        .ok_or_else(conflict);
                }
                if !live(record, now)
                    || record.resend_at <= now
                    || state.challenges.contains_key(&record.id)
                {
                    return Err(invalid());
                }
                let same_flow = |prior: &ChallengeRecord| {
                    prior.phone == record.phone
                        && prior.browser == record.browser
                        && prior.binding == record.binding
                };
                if state
                    .challenges
                    .values()
                    .any(|prior| same_flow(prior) && now < prior.resend_at)
                {
                    return Err(denied());
                }
                for prior in state
                    .challenges
                    .values_mut()
                    .filter(|prior| same_flow(prior) && prior.state == ChallengeState::Pending)
                {
                    prior.state = ChallengeState::Superseded;
                }
                state
                    .challenge_requests
                    .insert(record.operation, record.clone());
                state.challenges.insert(record.id, record.clone());
                Ok(record.clone())
            })
    }

    async fn lock_challenge(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
    ) -> Result<Option<ChallengeRecord>, DomainError> {
        self.0
            .with_read(tx, |state| Ok(state.identity.challenges.get(&id).cloned()))
    }

    async fn record_guess(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
        attempt: OperationKey,
        now: OffsetDateTime,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::Guess, |state| {
                if state.guesses.contains(&(id, attempt)) {
                    return Ok(());
                }
                let challenge = state
                    .challenges
                    .get_mut(&id)
                    .filter(|challenge| live(challenge, now))
                    .ok_or_else(denied)?;
                challenge.attempts_left -= 1;
                state.guesses.insert((id, attempt));
                Ok(())
            })
    }

    async fn consume_challenge(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
        browser: BindingDigest,
        binding: &OtpBinding,
        now: OffsetDateTime,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::ConsumeChallenge, |state| {
                let challenge = state
                    .challenges
                    .get_mut(&id)
                    .filter(|challenge| {
                        live(challenge, now)
                            && challenge.browser == browser
                            && challenge.binding == *binding
                    })
                    .ok_or_else(denied)?;
                challenge.state = ChallengeState::Consumed;
                Ok(())
            })
    }

    async fn reserve_dispatch(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
        slot: ProviderSlot,
        now: OffsetDateTime,
    ) -> Result<bool, DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::ReserveDispatch, |state| {
                if !state
                    .challenges
                    .get(&id)
                    .is_some_and(|challenge| live(challenge, now))
                {
                    return Ok(false);
                }
                let secondary = slot == ProviderSlot::Secondary;
                if secondary
                    && !matches!(
                        state.dispatches.get(&(id, false)),
                        Some(DispatchState::Recorded(
                            SubmissionOutcome::Rejected | SubmissionOutcome::Unavailable
                        ))
                    )
                {
                    return Ok(false);
                }
                let Entry::Vacant(entry) = state.dispatches.entry((id, secondary)) else {
                    return Ok(false);
                };
                entry.insert(DispatchState::Reserved);
                Ok(true)
            })
    }

    async fn record_dispatch(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
        slot: ProviderSlot,
        outcome: SubmissionOutcome,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::RecordDispatch, |state| {
                let slot = state
                    .dispatches
                    .get_mut(&(id, slot == ProviderSlot::Secondary))
                    .ok_or_else(conflict)?;
                match *slot {
                    DispatchState::Reserved => *slot = DispatchState::Recorded(outcome),
                    DispatchState::Recorded(prior) if prior == outcome => (),
                    DispatchState::Recorded(_) => return Err(idempotency_conflict()),
                }
                Ok(())
            })
    }

    async fn dispatch_state(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
        slot: ProviderSlot,
    ) -> Result<Option<DispatchState>, DomainError> {
        self.0.with_read(tx, |state| {
            Ok(state
                .identity
                .dispatches
                .get(&(id, slot == ProviderSlot::Secondary))
                .copied())
        })
    }

    async fn put_change_proof(
        &self,
        tx: &mut TxHandle,
        proof: &ChangeProof,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::ChangeProof, |state| {
                if proof.consumed_at.is_some()
                    || matches!(
                        proof.binding,
                        OtpBinding::SignIn | OtpBinding::PendingRestore(_)
                    )
                {
                    return Err(invalid());
                }
                insert_unique(&mut state.proofs, proof.id, *proof)
            })
    }

    async fn lock_change_proof(
        &self,
        tx: &mut TxHandle,
        proof: ChangeProofId,
    ) -> Result<Option<ChangeProof>, DomainError> {
        self.0
            .with_read(tx, |state| Ok(state.identity.proofs.get(&proof).copied()))
    }

    async fn consume_change_proof(
        &self,
        tx: &mut TxHandle,
        proof: ChangeProofId,
        binding: &OtpBinding,
        now: OffsetDateTime,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::ConsumeChangeProof, |state| {
                let proof = state
                    .proofs
                    .get_mut(&proof)
                    .filter(|record| {
                        record.binding == *binding
                            && now < record.expires_at
                            && record.consumed_at.is_none()
                    })
                    .ok_or_else(denied)?;
                proof.consumed_at = Some(now);
                Ok(())
            })
    }

    async fn invalidate_phone_proofs(
        &self,
        tx: &mut TxHandle,
        account: AccountId,
        phone: PhoneDigest,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::InvalidateProofs, |state| {
                for challenge in state.challenges.values_mut().filter(|challenge| {
                    challenge.state == ChallengeState::Pending
                        && (challenge.phone == phone || bound_to(&challenge.binding, account))
                }) {
                    challenge.state = ChallengeState::Superseded;
                }
                state
                    .proofs
                    .retain(|_, proof| !bound_to(&proof.binding, account));
                state
                    .approvals
                    .retain(|_, approval| approval.scope.account != account);
                Ok(())
            })
    }
}

#[async_trait::async_trait]
impl SessionRepository for FakeSessionRepository {
    async fn insert_session(
        &self,
        tx: &mut TxHandle,
        session: &SessionRecord,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::InsertSession, |state| {
                let account = state.active(session.account)?;
                if account.generation != session.generation
                    || session.expires_at <= session.issued_at
                    || session.revoked_at.is_some()
                {
                    return Err(denied());
                }
                if state.sessions.values().any(|prior| prior.id == session.id) {
                    return Err(conflict());
                }
                insert_unique(&mut state.sessions, session.digest, session.clone())
            })
    }

    async fn find_session(
        &self,
        tx: &mut TxHandle,
        digest: SessionDigest,
    ) -> Result<Option<SessionRecord>, DomainError> {
        self.0.with_read(tx, |state| {
            Ok(state.identity.sessions.get(&digest).cloned())
        })
    }

    async fn revoke_session(
        &self,
        tx: &mut TxHandle,
        session: UserSessionId,
        now: OffsetDateTime,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::RevokeSession, |state| {
                if let Some(record) = state
                    .sessions
                    .values_mut()
                    .find(|record| record.id == session)
                {
                    record.revoked_at.get_or_insert(now);
                }
                Ok(())
            })
    }

    async fn invalidate_sessions(
        &self,
        tx: &mut TxHandle,
        account: AccountId,
        now: OffsetDateTime,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::InvalidateSessions, |state| {
                for session in state
                    .sessions
                    .values_mut()
                    .filter(|record| record.account == account)
                {
                    session.revoked_at.get_or_insert(now);
                }
                Ok(())
            })
    }
}

#[async_trait::async_trait]
impl OriginRepository for FakeOriginRepository {
    async fn put_origin(
        &self,
        tx: &mut TxHandle,
        origin: &OriginRecord,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::PutOrigin, |state| {
                insert_unique(&mut state.origins, origin.key, origin.clone())
            })
    }

    async fn take_origin(
        &self,
        tx: &mut TxHandle,
        origin: OperationKey,
        browser: BindingDigest,
        disposition: OriginDisposition,
        now: OffsetDateTime,
    ) -> Result<OriginTake, DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::TakeOrigin, |state| {
                let record = state
                    .origins
                    .get(&origin)
                    .filter(|record| record.browser == browser && now < record.expires_at)
                    .ok_or_else(denied)?;
                // The origin key identifies one accepted disposition; using it as the
                // action key preserves that identity across ambiguous responses.
                let take = OriginTake {
                    record: record.clone(),
                    disposition,
                    action_key: origin,
                };
                insert_unique(&mut state.dispositions, origin, take.clone())?;
                Ok(take)
            })
    }

    async fn read_disposition(
        &self,
        tx: &mut TxHandle,
        origin: OperationKey,
        browser: BindingDigest,
    ) -> Result<Option<OriginTake>, DomainError> {
        self.0.with_read(tx, |state| {
            Ok(state
                .identity
                .dispositions
                .get(&origin)
                .filter(|take| take.record.browser == browser)
                .cloned())
        })
    }

    async fn record_resume(
        &self,
        tx: &mut TxHandle,
        origin: OperationKey,
        browser: BindingDigest,
        authority: &ResumeAuthority,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::TakeOrigin, |state| {
                if !state.dispositions.get(&origin).is_some_and(|take| {
                    take.record.browser == browser && take.disposition == OriginDisposition::Resume
                }) {
                    return Err(denied());
                }
                if state
                    .resume_authorities
                    .values()
                    .any(|existing| existing.operation == authority.operation)
                {
                    return Err(idempotency_conflict());
                }
                insert_unique(&mut state.resume_authorities, origin, *authority)
            })
    }

    async fn read_resume(
        &self,
        tx: &mut TxHandle,
        origin: OperationKey,
        browser: BindingDigest,
    ) -> Result<Option<ResumeAuthority>, DomainError> {
        self.0.with_read(tx, |state| {
            Ok(state
                .identity
                .resume_authorities
                .get(&origin)
                .copied()
                .filter(|_| {
                    state
                        .identity
                        .origins
                        .get(&origin)
                        .is_some_and(|record| record.browser == browser)
                }))
        })
    }
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    end: OffsetDateTime,
    count: u32,
}

fn charge_bucket(
    buckets: &mut BTreeMap<(bool, bool, [u8; 32]), Bucket>,
    key: (bool, bool, [u8; 32]),
    now: OffsetDateTime,
    end: OffsetDateTime,
    limit: NonZeroU32,
) -> Option<OffsetDateTime> {
    let bucket = buckets.entry(key).or_insert(Bucket { end, count: 0 });
    if now >= bucket.end {
        *bucket = Bucket { end, count: 0 };
    }
    let wait = (bucket.count >= limit.get()).then_some(bucket.end);
    bucket.count = bucket.count.saturating_add(1);
    wait
}

#[async_trait::async_trait]
impl RateLimiter for FakeRateLimiter {
    async fn charge_pair(
        &self,
        tx: &mut TxHandle,
        charge: &RateCharge,
    ) -> Result<RateDecision, DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::Charge, |state| {
                let end = charge
                    .now
                    .checked_add(charge.policy.window)
                    .filter(|end| *end > charge.now)
                    .ok_or_else(invalid)?;
                let verify = charge.purpose == RatePurpose::Verify;
                state
                    .phone_rate_subjects
                    .insert(charge.phone, charge.subject);
                let phone = charge_bucket(
                    &mut state.rate_buckets,
                    (verify, false, *charge.phone.as_bytes()),
                    charge.now,
                    end,
                    charge.policy.phone_limit,
                );
                let network = charge_bucket(
                    &mut state.rate_buckets,
                    (verify, true, *charge.network.as_bytes()),
                    charge.now,
                    end,
                    charge.policy.network_limit,
                );
                Ok(phone
                    .into_iter()
                    .chain(network)
                    .max()
                    .map_or(RateDecision::Allowed, RateDecision::WaitUntil))
            })
    }
}

#[async_trait::async_trait]
impl IdentityAuditRepository for FakeIdentityAuditRepository {
    async fn append(
        &self,
        tx: &mut TxHandle,
        key: OperationKey,
        event: &IdentityAuditEvent,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::Audit, |state| {
                match state.audit.entry(key) {
                    Entry::Vacant(entry) => {
                        entry.insert(event.clone());
                    }
                    Entry::Occupied(entry) if entry.get() == event => (),
                    Entry::Occupied(_) => return Err(idempotency_conflict()),
                }
                Ok(())
            })
    }
}

#[async_trait::async_trait]
impl AnalyticsRepository for FakeAnalyticsRepository {
    async fn record(
        &self,
        tx: &mut TxHandle,
        key: OperationKey,
        occurred_at: OffsetDateTime,
        event: &AnalyticsEvent,
    ) -> Result<(), DomainError> {
        self.0
            .with_identity_write(tx, IdentityWrite::Analytics, |state| {
                match state.analytics.entry(key) {
                    Entry::Vacant(entry) => {
                        entry.insert(event.clone());
                        state.analytics_times.insert(key, occurred_at);
                    }
                    Entry::Occupied(entry) if entry.get() == event => (),
                    Entry::Occupied(_) => return Err(idempotency_conflict()),
                }
                Ok(())
            })
    }

    async fn scan(
        &self,
        tx: &mut TxHandle,
        after: Option<(OffsetDateTime, OperationKey)>,
        limit: NonZeroU32,
    ) -> Result<Vec<CommittedAnalytics>, DomainError> {
        // The working state is the transaction's committed snapshot, so an uncommitted
        // or rolled-back record is never relayed, exactly like the durable cursor scan.
        self.0.with_read(tx, |state| {
            let mut rows: Vec<(OffsetDateTime, OperationKey)> = state
                .identity
                .analytics_times
                .iter()
                .map(|(key, at)| (*at, *key))
                .collect();
            rows.sort();
            Ok(rows
                .into_iter()
                .filter(|row| after.is_none_or(|cursor| *row > cursor))
                .take(usize::try_from(limit.get()).unwrap_or(usize::MAX))
                .filter_map(|(at, key)| {
                    state
                        .identity
                        .analytics
                        .get(&key)
                        .map(|event| CommittedAnalytics {
                            key,
                            occurred_at: at,
                            event: event.clone(),
                        })
                })
                .collect())
        })
    }
}

/// Process-local fixture handles. They model association and tamper rejection,
/// without providing a cryptographic implementation.
#[derive(Default)]
pub struct FakeIdentityCrypto(Mutex<FixtureSecrets>);

#[derive(Default)]
struct FixtureSecrets {
    sequence: u64,
    digests: Vec<(FixtureInput, [u8; 32])>,
    origins: BTreeMap<Vec<u8>, OriginClaims>,
    phones: BTreeMap<Vec<u8>, (AccountId, PhoneNumber)>,
    flow_phones: BTreeMap<Vec<u8>, (BindingDigest, PhoneNumber)>,
}

#[derive(PartialEq, Eq)]
enum FixtureInput {
    Otp(UserChallengeId, OtpBinding, OtpCode),
    Lookup(PhoneNumber),
    PhoneRate(PhoneNumber),
    NetworkRate(IpAddr),
    Session(Bearer),
    BrowserFlow(Bearer, Bearer),
    BrowserCsrf(Bearer),
    Verification(BindingDigest, UserChallengeId, OperationKey, String),
}

impl FixtureSecrets {
    fn next(&mut self) -> Result<u64, DomainError> {
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or_else(|| DomainError::unavailable(ErrorCode::SourceExhausted))?;
        Ok(self.sequence)
    }

    fn handle(&mut self, kind: u8) -> Result<[u8; 32], DomainError> {
        let mut bytes = [0; 32];
        bytes[0] = kind;
        bytes[24..].copy_from_slice(&self.next()?.to_be_bytes());
        Ok(bytes)
    }
}

impl FakeIdentityCrypto {
    fn with_secrets<T>(
        &self,
        run: impl FnOnce(&mut FixtureSecrets) -> Result<T, DomainError>,
    ) -> Result<T, DomainError> {
        let mut state = self
            .0
            .lock()
            .map_err(|_| DomainError::unavailable(ErrorCode::PrerequisiteUnavailable))?;
        run(&mut state)
    }

    fn digest(&self, input: FixtureInput) -> Result<[u8; 32], DomainError> {
        self.with_secrets(|state| {
            if let Some((_, digest)) = state.digests.iter().find(|(prior, _)| *prior == input) {
                return Ok(*digest);
            }
            let digest = state.handle(b'd')?;
            state.digests.push((input, digest));
            Ok(digest)
        })
    }
}

#[async_trait::async_trait]
impl IdentityCrypto for FakeIdentityCrypto {
    async fn issue_otp(&self) -> Result<OtpCode, DomainError> {
        // Keep fixture codes distinct from the zero-padded counters used for handles and IDs.
        self.with_secrets(|state| {
            let value = (state.next()? % 1_000_000 + 654_321) % 1_000_000;
            OtpCode::parse(&format!("{value:06}"))
        })
    }

    async fn digest_otp(
        &self,
        challenge: UserChallengeId,
        purpose: &OtpBinding,
        code: &OtpCode,
    ) -> Result<OtpDigest, DomainError> {
        self.digest(FixtureInput::Otp(challenge, *purpose, code.clone()))
            .map(OtpDigest::new)
    }

    async fn verify_otp(
        &self,
        challenge: UserChallengeId,
        purpose: &OtpBinding,
        code: &OtpCode,
        expected: OtpDigest,
    ) -> Result<bool, DomainError> {
        self.with_secrets(|state| {
            let input = FixtureInput::Otp(challenge, *purpose, code.clone());
            Ok(state
                .digests
                .iter()
                .any(|(prior, digest)| *digest == *expected.as_bytes() && *prior == input))
        })
    }

    async fn lookup_digest(&self, phone: &PhoneNumber) -> Result<PhoneDigest, DomainError> {
        self.digest(FixtureInput::Lookup(phone.clone()))
            .map(PhoneDigest::new)
    }

    async fn phone_rate_key(&self, phone: &PhoneNumber) -> Result<PhoneRateKey, DomainError> {
        self.digest(FixtureInput::PhoneRate(phone.clone()))
            .map(PhoneRateKey::new)
    }

    async fn network_rate_key(&self, network: IpAddr) -> Result<NetworkRateKey, DomainError> {
        self.digest(FixtureInput::NetworkRate(network))
            .map(NetworkRateKey::new)
    }

    async fn issue_bearer(&self) -> Result<Bearer, DomainError> {
        self.with_secrets(|state| state.handle(b'b').map(Bearer::from_bytes))
    }

    async fn digest_bearer(&self, bearer: &Bearer) -> Result<SessionDigest, DomainError> {
        self.digest(FixtureInput::Session(bearer.clone()))
            .map(SessionDigest::new)
    }

    async fn bind_browser_flow(
        &self,
        browser: &Bearer,
        tab: &Bearer,
    ) -> Result<BindingDigest, DomainError> {
        self.digest(FixtureInput::BrowserFlow(browser.clone(), tab.clone()))
            .map(BindingDigest::new)
    }

    async fn browser_csrf(&self, flow: &Bearer) -> Result<[u8; 32], DomainError> {
        self.digest(FixtureInput::BrowserCsrf(flow.clone()))
    }

    async fn verification_key(
        &self,
        binding: BindingDigest,
        challenge: UserChallengeId,
        nonce: OperationKey,
        submitted: &str,
    ) -> Result<OperationKey, DomainError> {
        self.digest(FixtureInput::Verification(
            binding,
            challenge,
            nonce,
            submitted.to_owned(),
        ))
        .map(OperationKey::new)
    }

    async fn sign_origin(&self, claims: &OriginClaims) -> Result<SignedOrigin, DomainError> {
        self.with_secrets(|state| {
            let envelope = state.handle(b'o')?.to_vec();
            state.origins.insert(envelope.clone(), *claims);
            Ok(SignedOrigin::from_envelope(envelope))
        })
    }

    async fn verify_origin(&self, reference: &SignedOrigin) -> Result<OriginClaims, DomainError> {
        self.with_secrets(|state| {
            state
                .origins
                .get(reference.expose())
                .copied()
                .ok_or_else(denied)
        })
    }

    async fn seal_flow_phone(
        &self,
        binding: BindingDigest,
        phone: &PhoneNumber,
    ) -> Result<EncryptedPhone, DomainError> {
        self.with_secrets(|state| {
            let envelope = state.handle(b'f')?.to_vec();
            state
                .flow_phones
                .insert(envelope.clone(), (binding, phone.clone()));
            Ok(EncryptedPhone::from_envelope(envelope))
        })
    }

    async fn open_flow_phone(
        &self,
        binding: BindingDigest,
        encrypted: &EncryptedPhone,
    ) -> Result<PhoneNumber, DomainError> {
        self.with_secrets(|state| {
            state
                .flow_phones
                .get(encrypted.expose())
                .filter(|(expected, _)| *expected == binding)
                .map(|(_, phone)| phone.clone())
                .ok_or_else(denied)
        })
    }

    async fn protect_phone(
        &self,
        record: AccountId,
        phone: &PhoneNumber,
    ) -> Result<EncryptedPhone, DomainError> {
        self.with_secrets(|state| {
            let envelope = state.handle(b'p')?.to_vec();
            state
                .phones
                .insert(envelope.clone(), (record, phone.clone()));
            Ok(EncryptedPhone::from_envelope(envelope))
        })
    }

    async fn open_phone(
        &self,
        record: AccountId,
        encrypted: &EncryptedPhone,
    ) -> Result<PhoneNumber, DomainError> {
        self.with_secrets(|state| {
            state
                .phones
                .get(encrypted.expose())
                .filter(|(id, _)| *id == record)
                .map(|(_, phone)| phone.clone())
                .ok_or_else(denied)
        })
    }
}

pub struct FakeIdentitySmsSender {
    state: Mutex<SmsFixture>,
    capture_socket: Option<(std::path::PathBuf, u8)>,
}

struct SmsFixture {
    outcomes: VecDeque<SubmissionOutcome>,
    captured: Vec<UserOtpSms>,
}

impl FakeIdentitySmsSender {
    #[must_use]
    pub fn scripted(outcomes: impl IntoIterator<Item = SubmissionOutcome>) -> Self {
        Self {
            state: Mutex::new(SmsFixture {
                outcomes: outcomes.into_iter().collect(),
                captured: Vec::new(),
            }),
            capture_socket: None,
        }
    }

    /// Stream synthetic digits to a browser harness over its private Unix socket.
    #[must_use]
    pub fn with_capture_socket(mut self, path: std::path::PathBuf, slot: u8) -> Self {
        self.capture_socket = Some((path, slot));
        self
    }

    #[must_use]
    /// # Panics
    /// Panics if the fixture mutex is poisoned.
    pub fn captured(&self) -> Vec<UserOtpSms> {
        self.state
            .lock()
            .expect("SMS fixture mutex poisoned")
            .captured
            .clone()
    }
}

#[async_trait::async_trait]
impl SmsSender for FakeIdentitySmsSender {
    async fn send_otp(&self, message: UserOtpSms) -> SubmissionOutcome {
        if let Some((path, slot)) = &self.capture_socket {
            use std::io::{Read as _, Write as _};
            let sent = std::os::unix::net::UnixStream::connect(path).and_then(|mut socket| {
                let timeout = Some(std::time::Duration::from_secs(1));
                socket.set_write_timeout(timeout)?;
                socket.set_read_timeout(timeout)?;
                let mut frame = [*slot; 7];
                frame[1..].copy_from_slice(message.code.expose());
                socket.write_all(&frame)?;
                socket.shutdown(std::net::Shutdown::Write)?;
                let mut ack = [0];
                socket.read_exact(&mut ack)?;
                if ack == *b"1" {
                    Ok(())
                } else {
                    Err(std::io::Error::other("fixture receiver refused submission"))
                }
            });
            if sent.is_err() {
                return SubmissionOutcome::Unknown;
            }
        }
        let mut state = self.state.lock().expect("SMS fixture mutex poisoned");
        if self.capture_socket.is_none() {
            state.captured.push(message);
        }
        state
            .outcomes
            .pop_front()
            .unwrap_or(SubmissionOutcome::Unavailable)
    }
}
