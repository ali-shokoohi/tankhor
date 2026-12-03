//! Pure identity boundary. The caller owns transactions and time sampling.

use std::{fmt, net::IpAddr, num::NonZeroU32};

use kernel::{
    error::{DomainError, ErrorCode},
    ids::{AccountId, AdminId, DeletionRequestId, UserChallengeId, UserSessionId, VersionId},
    locale::{Locale, Theme},
    ports::unit_of_work::TxHandle,
};
use time::{Duration, OffsetDateTime};

macro_rules! opaque_bytes {
    ($($name:ident),+ $(,)?) => {$(
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name([u8; 32]);

        impl $name {
            #[must_use]
            pub const fn new(bytes: [u8; 32]) -> Self {
                Self(bytes)
            }

            #[must_use]
            pub const fn as_bytes(&self) -> &[u8; 32] {
                &self.0
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "([redacted])"))
            }
        }
    )+};
}

opaque_bytes!(
    PhoneDigest,
    OtpDigest,
    BindingDigest,
    SessionDigest,
    PhoneRateKey,
    NetworkRateKey,
    OperationKey,
    ChangeProofId,
    ReviewedApprovalId,
);

macro_rules! protected_value {
    ($name:ident, $storage:ty, $output:ty, $expr:expr) => {
        #[derive(Clone, PartialEq, Eq)]
        pub struct $name($storage);

        impl $name {
            #[must_use]
            pub fn expose(&self) -> $output {
                ($expr)(&self.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "([redacted])"))
            }
        }
    };
}

protected_value!(PhoneNumber, String, &str, String::as_str);
protected_value!(OtpCode, [u8; 6], &[u8; 6], std::convert::identity);
protected_value!(Bearer, [u8; 32], &[u8; 32], std::convert::identity);
protected_value!(EncryptedPhone, Vec<u8>, &[u8], Vec::as_slice);
protected_value!(SignedOrigin, Vec<u8>, &[u8], Vec::as_slice);

impl PhoneNumber {
    /// Construct a canonical number for a transport or adapter. Local input
    /// normalisation belongs to the domain, before deriving any lookup key.
    ///
    /// # Errors
    /// Rejects input outside the canonical Iranian mobile form.
    pub fn from_canonical(input: &str) -> Result<Self, DomainError> {
        if input
            .strip_prefix("+989")
            .is_some_and(|tail| tail.len() == 9 && tail.bytes().all(|byte| byte.is_ascii_digit()))
        {
            Ok(Self(input.into()))
        } else {
            Err(DomainError::validation(ErrorCode::InvalidValue))
        }
    }
}

impl OtpCode {
    /// # Errors
    /// Rejects anything other than exactly six ASCII digits.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        let digits: [u8; 6] = value
            .as_bytes()
            .try_into()
            .map_err(|_| DomainError::validation(ErrorCode::InvalidValue))?;
        if digits.iter().all(u8::is_ascii_digit) {
            Ok(Self(digits))
        } else {
            Err(DomainError::validation(ErrorCode::InvalidValue))
        }
    }
}

impl Bearer {
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

impl EncryptedPhone {
    /// Only an identity crypto adapter constructs an authenticated envelope.
    #[must_use]
    pub const fn from_envelope(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }
}

impl SignedOrigin {
    #[must_use]
    pub const fn from_envelope(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountState {
    Active,
    PendingDeletion(DeletionRequestId),
    Blocked,
    Deactivated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preferences {
    pub locale: Locale,
    pub theme: Theme,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhoneRecord {
    pub digest: PhoneDigest,
    pub encrypted: EncryptedPhone,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRecord {
    pub id: AccountId,
    pub phone: PhoneRecord,
    pub state: AccountState,
    pub generation: u64,
    pub phone_version: u64,
    pub version: u64,
    pub preferences: Preferences,
}

/// Amount in product Tokens only. No IRR conversion or balance query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tokens(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrozenDeletion {
    pub id: DeletionRequestId,
    pub account: AccountId,
    pub operation: OperationKey,
    pub accepted_at: OffsetDateTime,
    pub deadline: OffsetDateTime,
    pub setting: VersionId,
    pub disclosed: Tokens,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DueDeletion {
    pub deadline: OffsetDateTime,
    pub request: DeletionRequestId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewedApproval {
    pub id: ReviewedApprovalId,
    pub case: OperationKey,
    pub reason: ReviewReason,
    pub actor: AdminId,
    pub proof: ChangeProofId,
    pub scope: ChangeScope,
    pub expires_at: OffsetDateTime,
    pub consumed_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewReason {
    LostNumber,
    RecycledNumber,
}

#[cfg_attr(any(test, feature = "mocks"), mockall::automock)]
#[async_trait::async_trait]
pub trait AccountRepository: Send + Sync {
    /// Serialise competing verified resolutions even when a phone has no row.
    async fn lock_phone(
        &self,
        tx: &mut TxHandle,
        phone: PhoneDigest,
    ) -> Result<Option<AccountRecord>, DomainError>;
    async fn resolve_verified_phone(
        &self,
        tx: &mut TxHandle,
        candidate: &AccountRecord,
    ) -> Result<AccountRecord, DomainError>;
    async fn lock_account(
        &self,
        tx: &mut TxHandle,
        account: AccountId,
    ) -> Result<Option<AccountRecord>, DomainError>;
    async fn update_preferences(
        &self,
        tx: &mut TxHandle,
        account: AccountId,
        expected_version: u64,
        preferences: Preferences,
    ) -> Result<(), DomainError>;
    async fn rebind_phone(
        &self,
        tx: &mut TxHandle,
        account: AccountId,
        expected_phone_version: u64,
        replacement: &PhoneRecord,
    ) -> Result<(), DomainError>;
    async fn put_approval(
        &self,
        tx: &mut TxHandle,
        approval: &ReviewedApproval,
    ) -> Result<(), DomainError>;
    async fn lock_approval(
        &self,
        tx: &mut TxHandle,
        approval: ReviewedApprovalId,
    ) -> Result<Option<ReviewedApproval>, DomainError>;
    async fn consume_approval(
        &self,
        tx: &mut TxHandle,
        approval: ReviewedApprovalId,
        now: OffsetDateTime,
    ) -> Result<(), DomainError>;
    async fn freeze_deletion(
        &self,
        tx: &mut TxHandle,
        request: &FrozenDeletion,
        expected_version: u64,
    ) -> Result<(), DomainError>;
    async fn lock_pending_deletion(
        &self,
        tx: &mut TxHandle,
        request: DeletionRequestId,
    ) -> Result<Option<FrozenDeletion>, DomainError>;
    async fn restore_account(
        &self,
        tx: &mut TxHandle,
        request: DeletionRequestId,
        now: OffsetDateTime,
    ) -> Result<AccountRecord, DomainError>;
    async fn scan_due(
        &self,
        tx: &mut TxHandle,
        after: Option<DueDeletion>,
        now: OffsetDateTime,
        limit: NonZeroU32,
    ) -> Result<Vec<DueDeletion>, DomainError>;
    async fn scrub_identity(
        &self,
        tx: &mut TxHandle,
        request: DeletionRequestId,
        now: OffsetDateTime,
    ) -> Result<bool, DomainError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangeScope {
    pub account: AccountId,
    pub phone_version: u64,
    pub phone: PhoneDigest,
    pub flow: OperationKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtpBinding {
    SignIn,
    PendingRestore(DeletionRequestId),
    OldPhone(ChangeScope),
    NewPhone(ChangeScope),
    ReviewedReplacement {
        case: OperationKey,
        scope: ChangeScope,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangeProof {
    pub id: ChangeProofId,
    pub binding: OtpBinding,
    pub expires_at: OffsetDateTime,
    pub consumed_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChallengeRecord {
    pub id: UserChallengeId,
    pub phone: PhoneDigest,
    pub browser: BindingDigest,
    pub binding: OtpBinding,
    pub digest: OtpDigest,
    pub expires_at: OffsetDateTime,
    pub resend_at: OffsetDateTime,
    pub attempts_left: u32,
    pub state: ChallengeState,
    pub operation: OperationKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChallengeState {
    Pending,
    Consumed,
    Superseded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderSlot {
    Primary,
    Secondary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmissionOutcome {
    Accepted,
    Rejected,
    Unavailable,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchState {
    Reserved,
    Recorded(SubmissionOutcome),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendInspection {
    Existing(Box<ChallengeRecord>),
    New { resend_at: Option<OffsetDateTime> },
}

impl Default for SendInspection {
    fn default() -> Self {
        Self::New { resend_at: None }
    }
}

#[cfg_attr(any(test, feature = "mocks"), mockall::automock)]
#[async_trait::async_trait]
pub trait OtpRepository: Send + Sync {
    /// Under the writer lock, reconcile a retry or read the cooldown of this flow.
    async fn inspect_send(
        &self,
        tx: &mut TxHandle,
        operation: OperationKey,
        phone: PhoneDigest,
        browser: BindingDigest,
        binding: &OtpBinding,
    ) -> Result<SendInspection, DomainError>;
    async fn issue_challenge(
        &self,
        tx: &mut TxHandle,
        record: &ChallengeRecord,
        now: OffsetDateTime,
    ) -> Result<ChallengeRecord, DomainError>;
    async fn lock_challenge(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
    ) -> Result<Option<ChallengeRecord>, DomainError>;
    async fn record_guess(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
        attempt: OperationKey,
        now: OffsetDateTime,
    ) -> Result<(), DomainError>;
    async fn consume_challenge(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
        browser: BindingDigest,
        binding: &OtpBinding,
        now: OffsetDateTime,
    ) -> Result<(), DomainError>;
    async fn reserve_dispatch(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
        slot: ProviderSlot,
        now: OffsetDateTime,
    ) -> Result<bool, DomainError>;
    async fn record_dispatch(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
        slot: ProviderSlot,
        outcome: SubmissionOutcome,
    ) -> Result<(), DomainError>;
    async fn dispatch_state(
        &self,
        tx: &mut TxHandle,
        id: UserChallengeId,
        slot: ProviderSlot,
    ) -> Result<Option<DispatchState>, DomainError>;
    async fn put_change_proof(
        &self,
        tx: &mut TxHandle,
        proof: &ChangeProof,
    ) -> Result<(), DomainError>;
    async fn lock_change_proof(
        &self,
        tx: &mut TxHandle,
        proof: ChangeProofId,
    ) -> Result<Option<ChangeProof>, DomainError>;
    async fn consume_change_proof(
        &self,
        tx: &mut TxHandle,
        proof: ChangeProofId,
        binding: &OtpBinding,
        now: OffsetDateTime,
    ) -> Result<(), DomainError>;
    async fn invalidate_phone_proofs(
        &self,
        tx: &mut TxHandle,
        account: AccountId,
        phone: PhoneDigest,
    ) -> Result<(), DomainError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRecord {
    pub id: UserSessionId,
    pub account: AccountId,
    pub digest: SessionDigest,
    pub generation: u64,
    pub issued_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub revoked_at: Option<OffsetDateTime>,
}

#[cfg_attr(any(test, feature = "mocks"), mockall::automock)]
#[async_trait::async_trait]
pub trait SessionRepository: Send + Sync {
    async fn insert_session(
        &self,
        tx: &mut TxHandle,
        session: &SessionRecord,
    ) -> Result<(), DomainError>;
    async fn find_session(
        &self,
        tx: &mut TxHandle,
        digest: SessionDigest,
    ) -> Result<Option<SessionRecord>, DomainError>;
    async fn revoke_session(
        &self,
        tx: &mut TxHandle,
        session: UserSessionId,
        now: OffsetDateTime,
    ) -> Result<(), DomainError>;
    async fn invalidate_sessions(
        &self,
        tx: &mut TxHandle,
        account: AccountId,
        now: OffsetDateTime,
    ) -> Result<(), DomainError>;
}

// The persistence envelope never travels in a URL or browser-supplied state.
// The origin domain owns its typed selection vocabulary and encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginRecord {
    pub key: OperationKey,
    pub browser: BindingDigest,
    pub expires_at: OffsetDateTime,
    pub selection: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginDisposition {
    Resume,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginTake {
    pub record: OriginRecord,
    pub disposition: OriginDisposition,
    pub action_key: OperationKey,
}

/// Authority for an origin resumed as part of a committed verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResumeAuthority {
    pub account: AccountId,
    pub challenge: UserChallengeId,
    pub operation: OperationKey,
}

#[cfg_attr(any(test, feature = "mocks"), mockall::automock)]
#[async_trait::async_trait]
pub trait OriginRepository: Send + Sync {
    async fn put_origin(&self, tx: &mut TxHandle, origin: &OriginRecord)
    -> Result<(), DomainError>;
    async fn take_origin(
        &self,
        tx: &mut TxHandle,
        origin: OperationKey,
        browser: BindingDigest,
        disposition: OriginDisposition,
        now: OffsetDateTime,
    ) -> Result<OriginTake, DomainError>;
    async fn read_disposition(
        &self,
        tx: &mut TxHandle,
        origin: OperationKey,
        browser: BindingDigest,
    ) -> Result<Option<OriginTake>, DomainError>;
    async fn record_resume(
        &self,
        tx: &mut TxHandle,
        origin: OperationKey,
        browser: BindingDigest,
        authority: &ResumeAuthority,
    ) -> Result<(), DomainError>;
    async fn read_resume(
        &self,
        tx: &mut TxHandle,
        origin: OperationKey,
        browser: BindingDigest,
    ) -> Result<Option<ResumeAuthority>, DomainError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RatePurpose {
    Send,
    Verify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RatePolicy {
    pub phone_limit: NonZeroU32,
    pub network_limit: NonZeroU32,
    pub window: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateCharge {
    pub subject: PhoneDigest,
    pub phone: PhoneRateKey,
    pub network: NetworkRateKey,
    pub purpose: RatePurpose,
    pub now: OffsetDateTime,
    pub policy: RatePolicy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateDecision {
    Allowed,
    WaitUntil(OffsetDateTime),
}

#[cfg_attr(any(test, feature = "mocks"), mockall::automock)]
#[async_trait::async_trait]
pub trait RateLimiter: Send + Sync {
    async fn charge_pair(
        &self,
        tx: &mut TxHandle,
        charge: &RateCharge,
    ) -> Result<RateDecision, DomainError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OriginClaims {
    pub origin: OperationKey,
    pub browser: BindingDigest,
    pub expires_at: OffsetDateTime,
}

#[cfg_attr(any(test, feature = "mocks"), mockall::automock)]
#[async_trait::async_trait]
pub trait IdentityCrypto: Send + Sync {
    async fn issue_otp(&self) -> Result<OtpCode, DomainError>;
    async fn digest_otp(
        &self,
        challenge: UserChallengeId,
        purpose: &OtpBinding,
        code: &OtpCode,
    ) -> Result<OtpDigest, DomainError>;
    async fn verify_otp(
        &self,
        challenge: UserChallengeId,
        purpose: &OtpBinding,
        code: &OtpCode,
        expected: OtpDigest,
    ) -> Result<bool, DomainError>;
    async fn lookup_digest(&self, phone: &PhoneNumber) -> Result<PhoneDigest, DomainError>;
    async fn phone_rate_key(&self, phone: &PhoneNumber) -> Result<PhoneRateKey, DomainError>;
    async fn network_rate_key(&self, network: IpAddr) -> Result<NetworkRateKey, DomainError>;
    async fn issue_bearer(&self) -> Result<Bearer, DomainError>;
    async fn digest_bearer(&self, bearer: &Bearer) -> Result<SessionDigest, DomainError>;
    async fn bind_browser_flow(
        &self,
        browser: &Bearer,
        tab: &Bearer,
    ) -> Result<BindingDigest, DomainError>;
    async fn browser_csrf(&self, flow: &Bearer) -> Result<[u8; 32], DomainError>;
    async fn verification_key(
        &self,
        binding: BindingDigest,
        challenge: UserChallengeId,
        nonce: OperationKey,
        submitted: &str,
    ) -> Result<OperationKey, DomainError>;
    async fn sign_origin(&self, claims: &OriginClaims) -> Result<SignedOrigin, DomainError>;
    async fn verify_origin(&self, reference: &SignedOrigin) -> Result<OriginClaims, DomainError>;
    async fn seal_flow_phone(
        &self,
        binding: BindingDigest,
        phone: &PhoneNumber,
    ) -> Result<EncryptedPhone, DomainError>;
    async fn open_flow_phone(
        &self,
        binding: BindingDigest,
        encrypted: &EncryptedPhone,
    ) -> Result<PhoneNumber, DomainError>;
    async fn protect_phone(
        &self,
        record: AccountId,
        phone: &PhoneNumber,
    ) -> Result<EncryptedPhone, DomainError>;
    async fn open_phone(
        &self,
        record: AccountId,
        encrypted: &EncryptedPhone,
    ) -> Result<PhoneNumber, DomainError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserOtpSms {
    pub challenge: UserChallengeId,
    pub recipient: PhoneNumber,
    pub code: OtpCode,
    pub expires_at: OffsetDateTime,
}

#[cfg_attr(any(test, feature = "mocks"), mockall::automock)]
#[async_trait::async_trait]
pub trait SmsSender: Send + Sync {
    /// Submit once. Acceptance is not delivery; failover belongs to the caller.
    async fn send_otp(&self, message: UserOtpSms) -> SubmissionOutcome;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentityAuditEvent {
    AssistedPhoneChange {
        actor: AdminId,
        case: OperationKey,
        reason: ReviewReason,
        occurred_at: OffsetDateTime,
    },
    IdentityErased {
        request: DeletionRequestId,
        occurred_at: OffsetDateTime,
    },
}

#[cfg_attr(any(test, feature = "mocks"), mockall::automock)]
#[async_trait::async_trait]
pub trait IdentityAuditRepository: Send + Sync {
    async fn append(
        &self,
        tx: &mut TxHandle,
        event_key: OperationKey,
        event: &IdentityAuditEvent,
    ) -> Result<(), DomainError>;
}

/// Bounded origin category for redacted analytics (PRD §13). Carries only the closed
/// handoff row, never a raw selection, item reference or URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginCategory {
    AccountAccess,
    TryOn,
    SetAside,
    PermanentPhoto,
    Saved,
    RingModel,
    Sample,
    CreateProject,
}

/// Bounded reason for a classified OTP submission failure (web contract). The three
/// values are the closed, non-enumerating reasons a provider disposition may expose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthFailure {
    Rejected,
    Unavailable,
    Unknown,
}

/// One committed, redacted behavioural fact (PRD §13). The vocabulary is closed and no
/// variant can carry a phone, code, cookie, session or origin handle, IP address, key,
/// media, measurement or payment value; `Tokens` carries only the already-disclosed
/// balance figure that the deletion review itself revealed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnalyticsEvent {
    AuthPromptShown {
        origin: OriginCategory,
    },
    AuthCodeSent {
        provider: ProviderSlot,
    },
    AuthCodeFailed {
        provider: ProviderSlot,
        reason: AuthFailure,
    },
    AuthCompleted {
        account: AccountId,
        origin: OriginCategory,
        new_account: bool,
    },
    AuthCancelled {
        origin: OriginCategory,
    },
    AccountDeletionRequested {
        account: AccountId,
        disclosed: Tokens,
    },
    AccountRestored {
        account: AccountId,
    },
    AccountDeletedFinal {
        account: AccountId,
    },
}

/// Redacted behavioural telemetry, deliberately separate from the restricted,
/// append-only identity audit. Like the audit, a record joins the caller's
/// transaction: a rollback leaves nothing behind and a duplicate event key for the
/// same committed fact is idempotent. Cancellation, refusal, rollback and idempotent
/// replays must reach this sink with no event at all.
#[cfg_attr(any(test, feature = "mocks"), mockall::automock)]
#[async_trait::async_trait]
pub trait AnalyticsRepository: Send + Sync {
    async fn record(
        &self,
        tx: &mut TxHandle,
        event_key: OperationKey,
        occurred_at: OffsetDateTime,
        event: &AnalyticsEvent,
    ) -> Result<(), DomainError>;

    /// Read up to `limit` committed events in durable order, strictly after the
    /// `(occurred_at, event_key)` cursor, for the telemetry relay only. Nothing is
    /// mutated; an uncommitted or rolled-back record is never returned.
    async fn scan(
        &self,
        tx: &mut TxHandle,
        after: Option<(OffsetDateTime, OperationKey)>,
        limit: NonZeroU32,
    ) -> Result<Vec<CommittedAnalytics>, DomainError>;
}

/// One committed analytics row as the durable relay reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommittedAnalytics {
    pub key: OperationKey,
    pub occurred_at: OffsetDateTime,
    pub event: AnalyticsEvent,
}
