//! Target phone proof and protected identity authorization jointly permit enrollment.
use crate::{
    domain::{
        admin_state::AdminState,
        audit::{
            Actor, AuditAction, AuditEntry, AuditInput, AuditMetadata, Factor, ReasonCode, Subject,
        },
        auth_state::{AuthBinding, AuthInput, AuthPurpose, AuthStage, AuthState},
        secrets::SecretBytes,
        security_policy::SecurityPolicy,
    },
    ports::{
        admin_authenticator::{
            AdminAuthenticator, CeremonyContext, PasskeyFinish, PasskeyStart, ProtectionContext,
            TokenPurpose, TotpCheck,
        },
        admin_credential_repository::{
            AdminCredentialRepository, CredentialMaterial, CredentialRecord,
        },
        admin_repository::AdminRepository,
        audit_repository::AuditRepository,
        session_store::{PendingCheck, PendingRecord, PendingView, SessionRecord, SessionStore},
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::CredentialId,
    ports::{
        clock::Clock,
        id_generator::IdGenerator,
        unit_of_work::{TransactionMode, TxHandle, UnitOfWork},
    },
};

#[derive(Debug, Clone)]
pub struct BeginPasskeyEnrollmentInput {
    pub proof: PendingCheck,
}
#[derive(Debug)]
pub struct PasskeyEnrollmentOptions {
    pub token: SecretBytes,
    pub binding: AuthBinding,
    pub credential: CredentialId,
    pub public_options: SecretBytes,
}
pub struct BeginPasskeyEnrollment<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub admins: &'a dyn AdminRepository,
    pub sessions: &'a dyn SessionStore,
    pub audit: &'a dyn AuditRepository,
    pub authenticator: &'a dyn AdminAuthenticator,
    pub clock: &'a dyn Clock,
    pub ids: &'a dyn IdGenerator,
    pub policy: &'a SecurityPolicy,
}
impl BeginPasskeyEnrollment<'_> {
    /// # Errors
    /// Refuses missing/stale identity authorization or invalid/replayed primary proof.
    pub async fn execute(
        &self,
        input: BeginPasskeyEnrollmentInput,
    ) -> Result<PasskeyEnrollmentOptions, DomainError> {
        self.begin(input, Flow::Ordinary).await
    }

    /// # Errors
    /// Requires a maintenance primary proof and its still-live restore approval.
    pub async fn begin_maintenance(
        &self,
        input: BeginPasskeyEnrollmentInput,
    ) -> Result<PasskeyEnrollmentOptions, DomainError> {
        self.begin(input, Flow::Maintenance).await
    }

    async fn begin(
        &self,
        mut input: BeginPasskeyEnrollmentInput,
        flow: Flow,
    ) -> Result<PasskeyEnrollmentOptions, DomainError> {
        input.proof.now = self.clock.now().await?;
        let (admin, primary, authorized_until) = flow
            .primary_snapshot(self.uow, self.admins, self.sessions, &input.proof)
            .await?;
        let credential = self.ids.next_credential_id().await?;
        let created_at = self.clock.now().await?;
        let mut binding = primary.state.binding().clone();
        binding.stage = AuthStage::Passkey;
        binding.credential_revision = Some(1);
        let expires_at = created_at
            .checked_add(
                time::Duration::try_from(self.policy.ceremony_ttl()).map_err(|_| denied())?,
            )
            .ok_or_else(denied)?
            .min(primary.state.expires_at())
            .min(authorized_until);
        let created_at = super::passkey::ceremony_instant(created_at)?;
        let expires_at = super::passkey::ceremony_instant(expires_at)?;
        let state = AuthState::try_from(AuthInput {
            id: self.ids.next_challenge_id().await?,
            binding: binding.clone(),
            primary_verified_at: Some(super::passkey::ceremony_instant(
                primary.state.primary_verified_at(),
            )?),
            created_at,
            expires_at,
        })?;
        let challenge = self
            .authenticator
            .begin_passkey(registration_request(&state, credential, self.policy))
            .await?;
        let token = self
            .authenticator
            .issue_token(TokenPurpose::Ceremony)
            .await?;
        let reference = self
            .authenticator
            .token_digest(TokenPurpose::Ceremony, token.clone())
            .await?;
        let pending = PendingRecord::new(reference, state, Some(challenge.protected_state), None)?;
        let audit_id = self.ids.next_audit_id().await?;
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let result = async {
            input.proof.now = locked_now(self.admins, self.clock, &mut tx, &admin).await?;
            flow.authorize(
                self.admins,
                &mut tx,
                &admin,
                &input.proof,
                AuthStage::PrimaryVerified,
            )
            .await?;
            if self
                .sessions
                .read_pending(&mut tx, input.proof.clone())
                .await?
                != primary
            {
                return Err(denied());
            }
            pending
                .state()
                .check(pending.state().binding(), &admin, input.proof.now)?;
            self.sessions.consume_pending(&mut tx, input.proof).await?;
            self.sessions.create_pending(&mut tx, pending).await?;
            self.audit
                .append(
                    &mut tx,
                    AuditEntry::try_from(AuditInput {
                        id: audit_id,
                        event_key: audit_id,
                        actor: Some(Actor::Admin(admin.id())),
                        action: Some(AuditAction::EnrollmentStarted),
                        subject: Some(Subject::Admin(admin.id())),
                        occurred_at: Some(self.clock.now().await?),
                        reason: Some(ReasonCode::Authentication),
                        metadata: AuditMetadata::Factor(Factor::Passkey),
                    })?,
                )
                .await
        }
        .await;
        if let Err(error) = result {
            self.uow.rollback(tx).await?;
            return Err(error);
        }
        self.uow.commit(tx).await?;
        Ok(PasskeyEnrollmentOptions {
            token,
            binding,
            credential,
            public_options: challenge.public_options,
        })
    }
}

/// Selected by the service entry point, never inferred from caller-supplied bindings.
#[derive(Clone, Copy)]
enum Flow {
    Ordinary,
    Maintenance,
}

impl Flow {
    fn snapshot_mode(self) -> TransactionMode {
        match self {
            Self::Ordinary => TransactionMode::ReadOnly,
            // live_restore_grant takes row locks, even during pre-verification.
            Self::Maintenance => TransactionMode::ReadWrite,
        }
    }

    async fn primary_snapshot(
        self,
        uow: &dyn UnitOfWork,
        admins: &dyn AdminRepository,
        sessions: &dyn SessionStore,
        proof: &PendingCheck,
    ) -> Result<(AdminState, PendingView, time::OffsetDateTime), DomainError> {
        let mut tx = uow.begin(self.snapshot_mode()).await?;
        let result = async {
            let admin = admins
                .get(&mut tx, proof.binding.target)
                .await?
                .ok_or_else(denied)?;
            let until = self
                .authorize(admins, &mut tx, &admin, proof, AuthStage::PrimaryVerified)
                .await?;
            let primary = sessions.read_pending(&mut tx, proof.clone()).await?;
            Ok((admin, primary, until))
        }
        .await;
        match result {
            Ok(value) => {
                uow.commit(tx).await?;
                Ok(value)
            }
            Err(error) => {
                uow.rollback(tx).await?;
                Err(error)
            }
        }
    }

    async fn authorize(
        self,
        admins: &dyn AdminRepository,
        tx: &mut TxHandle,
        admin: &AdminState,
        proof: &PendingCheck,
        stage: AuthStage,
    ) -> Result<time::OffsetDateTime, DomainError> {
        let binding = &proof.binding;
        if binding.stage != stage
            || binding.credential_revision != (stage != AuthStage::PrimaryVerified).then_some(1)
            || binding.target != admin.id()
            || binding.epoch != admin.epoch()
        {
            return Err(denied());
        }
        match (self, binding.purpose) {
            (Self::Ordinary, AuthPurpose::Enrollment(purpose)) => {
                admin.check_enrollment(binding.target, purpose, binding.epoch, proof.now)?;
                Ok(admin.enrollment().ok_or_else(denied)?.expires_at())
            }
            (Self::Maintenance, AuthPurpose::Maintenance(approval)) => {
                let claim = admins
                    .live_restore_grant(tx, approval, binding.target, proof.now)
                    .await?;
                Ok(claim.expires_at)
            }
            _ => Err(denied()),
        }
    }
}
fn denied() -> DomainError {
    DomainError::unauthorised(ErrorCode::AuthenticationRequired)
}

async fn locked_now(
    admins: &dyn AdminRepository,
    clock: &dyn Clock,
    tx: &mut TxHandle,
    snapshot: &AdminState,
) -> Result<time::OffsetDateTime, DomainError> {
    if admins.lock(tx, vec![snapshot.id()]).await?.as_slice() != std::slice::from_ref(snapshot) {
        return Err(denied());
    }
    clock.now().await
}

#[derive(Debug, Clone)]
pub struct BeginTotpEnrollmentInput {
    pub proof: PendingCheck,
    /// Authenticated old ceremony to supersede when restarting after a lost response.
    pub predecessor: Option<PendingCheck>,
}

/// Only the authenticated one-time presentation response may render `provisioning`.
/// Its secret wrapper redacts Debug; never serialize this DTO into a URL or a query.
#[derive(Debug)]
pub struct TotpEnrollmentPresentation {
    pub token: SecretBytes,
    pub binding: AuthBinding,
    pub credential: CredentialId,
    pub provisioning: SecretBytes,
    pub no_store: bool,
}

pub struct BeginTotpEnrollment<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub admins: &'a dyn AdminRepository,
    pub sessions: &'a dyn SessionStore,
    pub audit: &'a dyn AuditRepository,
    pub authenticator: &'a dyn AdminAuthenticator,
    pub clock: &'a dyn Clock,
    pub ids: &'a dyn IdGenerator,
    pub policy: &'a SecurityPolicy,
}

impl BeginTotpEnrollment<'_> {
    /// # Errors
    /// Refuses invalid authority, stale/replayed primary state or unresolved commits.
    /// Decryption failure after commit does not undo the presentation mark.
    pub async fn execute(
        &self,
        input: BeginTotpEnrollmentInput,
    ) -> Result<TotpEnrollmentPresentation, DomainError> {
        self.begin(input, Flow::Ordinary).await
    }

    /// # Errors
    /// Requires a maintenance primary proof and its still-live restore approval.
    pub async fn begin_maintenance(
        &self,
        input: BeginTotpEnrollmentInput,
    ) -> Result<TotpEnrollmentPresentation, DomainError> {
        self.begin(input, Flow::Maintenance).await
    }

    async fn begin(
        &self,
        mut input: BeginTotpEnrollmentInput,
        flow: Flow,
    ) -> Result<TotpEnrollmentPresentation, DomainError> {
        input.proof.now = self.clock.now().await?;
        let (admin, primary, authorized_until) = flow
            .primary_snapshot(self.uow, self.admins, self.sessions, &input.proof)
            .await?;
        let credential = self.ids.next_credential_id().await?;
        let (state, context) = self
            .ceremony(authorized_until, &primary, credential)
            .await?;
        let binding = state.binding().clone();
        let enrollment = self.authenticator.begin_totp(context.clone()).await?;
        let token = self
            .authenticator
            .issue_token(TokenPurpose::Ceremony)
            .await?;
        let reference = self
            .authenticator
            .token_digest(TokenPurpose::Ceremony, token.clone())
            .await?;
        let pending = PendingRecord::new(
            reference.clone(),
            state,
            Some(enrollment.envelope),
            Some(enrollment.protected_provisioning),
        )?;
        let audit_id = self.ids.next_audit_id().await?;
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let result = async {
            input.proof.now = locked_now(self.admins, self.clock, &mut tx, &admin).await?;
            flow.authorize(
                self.admins,
                &mut tx,
                &admin,
                &input.proof,
                AuthStage::PrimaryVerified,
            )
            .await?;
            if self
                .sessions
                .read_pending(&mut tx, input.proof.clone())
                .await?
                != primary
            {
                return Err(denied());
            }
            pending.state().check(&binding, &admin, input.proof.now)?;
            if let Some(mut predecessor) = input.predecessor {
                if predecessor.binding != binding {
                    return Err(denied());
                }
                predecessor.now = input.proof.now;
                self.sessions
                    .supersede_pending(&mut tx, predecessor)
                    .await?;
            }
            self.sessions
                .consume_pending(&mut tx, input.proof.clone())
                .await?;
            self.sessions.create_pending(&mut tx, pending).await?;
            let envelope = self
                .sessions
                .present_provisioning(
                    &mut tx,
                    PendingCheck {
                        reference,
                        binding: binding.clone(),
                        now: input.proof.now,
                    },
                )
                .await?;
            self.audit
                .append(
                    &mut tx,
                    totp_start_audit(audit_id, &admin, input.proof.now)?,
                )
                .await?;
            Ok(envelope)
        }
        .await;
        let envelope = match result {
            Ok(envelope) => envelope,
            Err(error) => {
                self.uow.rollback(tx).await?;
                return Err(error);
            }
        };
        self.uow.commit(tx).await?;
        let provisioning = self
            .authenticator
            .unprotect(ProtectionContext::Ceremony(context), envelope)
            .await?;
        Ok(TotpEnrollmentPresentation {
            token,
            binding,
            credential,
            provisioning,
            no_store: true,
        })
    }

    async fn ceremony(
        &self,
        authorized_until: time::OffsetDateTime,
        primary: &PendingView,
        credential: CredentialId,
    ) -> Result<(AuthState, CeremonyContext), DomainError> {
        let created_at = self.clock.now().await?;
        let mut binding = primary.state.binding().clone();
        binding.stage = AuthStage::Totp;
        binding.credential_revision = Some(1);
        let expires_at = created_at
            .checked_add(
                time::Duration::try_from(self.policy.ceremony_ttl()).map_err(|_| denied())?,
            )
            .ok_or_else(denied)?
            .min(primary.state.expires_at())
            .min(authorized_until);
        let state = AuthState::try_from(AuthInput {
            id: self.ids.next_challenge_id().await?,
            binding: binding.clone(),
            primary_verified_at: Some(primary.state.primary_verified_at()),
            created_at,
            expires_at,
        })?;
        let context = CeremonyContext {
            challenge: state.id(),
            binding,
            credential: Some(credential),
            primary_verified_at: state.primary_verified_at(),
            created_at,
            expires_at,
        };
        Ok((state, context))
    }
}

fn totp_start_audit(
    id: kernel::ids::AuditId,
    admin: &AdminState,
    now: time::OffsetDateTime,
) -> Result<AuditEntry, DomainError> {
    AuditEntry::try_from(AuditInput {
        id,
        event_key: id,
        actor: Some(Actor::Admin(admin.id())),
        action: Some(AuditAction::EnrollmentStarted),
        subject: Some(Subject::Admin(admin.id())),
        occurred_at: Some(now),
        reason: Some(ReasonCode::Authentication),
        metadata: AuditMetadata::Factor(Factor::Totp),
    })
}

#[derive(Debug, Clone)]
pub struct FinishPasskeyEnrollmentInput {
    pub proof: PendingCheck,
    pub credential: CredentialId,
    pub response: SecretBytes,
}

#[derive(Debug)]
pub struct CompletedEnrollment {
    pub token: SecretBytes,
}

pub struct FinishPasskeyEnrollment<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub admins: &'a dyn AdminRepository,
    pub credentials: &'a dyn AdminCredentialRepository,
    pub sessions: &'a dyn SessionStore,
    pub audit: &'a dyn AuditRepository,
    pub authenticator: &'a dyn AdminAuthenticator,
    pub clock: &'a dyn Clock,
    pub ids: &'a dyn IdGenerator,
    pub policy: &'a SecurityPolicy,
}

impl FinishPasskeyEnrollment<'_> {
    /// # Errors
    /// Invalid, stale or replayed ceremonies and failed audit never grant access.
    /// Unknown commit remains an error rather than a returned session capability.
    pub async fn execute(
        &self,
        input: FinishPasskeyEnrollmentInput,
    ) -> Result<CompletedEnrollment, DomainError> {
        let finisher = self.finisher();
        let checked = self.verify(input, Flow::Ordinary).await?;
        finisher
            .complete(checked, self.authenticator, self.policy)
            .await
    }

    /// # Errors
    /// Requires a verified registration bound to the exact unspent restore approval.
    pub async fn finish_maintenance(
        &self,
        input: FinishPasskeyEnrollmentInput,
    ) -> Result<(), DomainError> {
        let checked = self.verify(input, Flow::Maintenance).await?;
        self.finisher().complete_maintenance(checked).await
    }

    fn finisher(&self) -> Finisher<'_> {
        Finisher {
            uow: self.uow,
            admins: self.admins,
            sessions: self.sessions,
            credentials: self.credentials,
            audit: self.audit,
            clock: self.clock,
            ids: self.ids,
        }
    }

    async fn verify(
        &self,
        mut input: FinishPasskeyEnrollmentInput,
        flow: Flow,
    ) -> Result<Verified, DomainError> {
        input.proof.now = self.clock.now().await?;
        let (admin, pending, protected_state) = self
            .finisher()
            .snapshot(&input.proof, AuthStage::Passkey, flow)
            .await?;
        let verified = self
            .authenticator
            .finish_passkey(PasskeyFinish {
                request: registration_request(&pending.state, input.credential, self.policy),
                protected_state,
                response: input.response,
                now: self.clock.now().await?,
            })
            .await?;
        let credential = CredentialRecord::new(
            crate::domain::credential_state::CredentialState::new(
                input.credential,
                admin.id(),
                crate::domain::credential_state::CredentialKind::Passkey,
                admin.epoch(),
                1,
            )?,
            CredentialMaterial::Passkey {
                credential_id: verified.credential_id,
                credential: verified.credential,
            },
        )?;
        Ok(Verified {
            proof: input.proof,
            admin,
            pending,
            credential,
            factor: VerifiedFactor::Passkey,
        })
    }
}

struct Finisher<'a> {
    uow: &'a dyn UnitOfWork,
    admins: &'a dyn AdminRepository,
    credentials: &'a dyn AdminCredentialRepository,
    sessions: &'a dyn SessionStore,
    audit: &'a dyn AuditRepository,
    clock: &'a dyn Clock,
    ids: &'a dyn IdGenerator,
}
struct Verified {
    proof: PendingCheck,
    admin: AdminState,
    pending: PendingView,
    credential: CredentialRecord,
    factor: VerifiedFactor,
}
#[derive(Clone, Copy)]
enum VerifiedFactor {
    Passkey,
    Totp { step: u64 },
}
impl VerifiedFactor {
    fn factor(self) -> Factor {
        match self {
            Self::Passkey => Factor::Passkey,
            Self::Totp { .. } => Factor::Totp,
        }
    }
    fn stage(self) -> AuthStage {
        match self {
            Self::Passkey => AuthStage::Passkey,
            Self::Totp { .. } => AuthStage::Totp,
        }
    }
}

impl Finisher<'_> {
    async fn complete(
        &self,
        checked: Verified,
        authenticator: &dyn AdminAuthenticator,
        policy: &SecurityPolicy,
    ) -> Result<CompletedEnrollment, DomainError> {
        let token = authenticator.issue_token(TokenPurpose::Session).await?;
        let digest = authenticator
            .token_digest(TokenPurpose::Session, token.clone())
            .await?;
        let session_id = self.ids.next_session_id().await?;
        let event_id = self.ids.next_audit_id().await?;
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let result = async {
            let now = self
                .consume_proof(&mut tx, &checked, Flow::Ordinary)
                .await?;
            let admin = checked.admin;
            let factor = checked.factor.factor();
            self.admins
                .consume_enrollment(
                    &mut tx,
                    admin.id(),
                    admin.enrollment().ok_or_else(denied)?.clone(),
                    now,
                )
                .await?;
            self.record(&mut tx, checked.credential, checked.factor)
                .await?;
            self.admins
                .restore(&mut tx, admin.id(), admin.epoch())
                .await?;
            let state = enrollment_session(session_id, &admin, now, policy, factor)?;
            self.sessions
                .insert(&mut tx, SessionRecord { digest, state })
                .await?;
            self.audit
                .append(
                    &mut tx,
                    AuditEntry::try_from(AuditInput {
                        id: event_id,
                        event_key: event_id,
                        actor: Some(Actor::Admin(admin.id())),
                        action: Some(AuditAction::EnrollmentConfirmed),
                        subject: Some(Subject::Admin(admin.id())),
                        occurred_at: Some(now),
                        reason: Some(ReasonCode::Authentication),
                        metadata: enrollment_metadata(&admin, factor)?,
                    })?,
                )
                .await
        }
        .await;
        if let Err(error) = result {
            self.uow.rollback(tx).await?;
            return Err(error);
        }
        self.uow.commit(tx).await?;
        Ok(CompletedEnrollment { token })
    }

    async fn complete_maintenance(&self, checked: Verified) -> Result<(), DomainError> {
        let AuthPurpose::Maintenance(approval) = checked.proof.binding.purpose else {
            return Err(denied());
        };
        let target = checked.admin.id();
        let event = self.ids.next_audit_id().await?;
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await?;
        let result = async {
            let now = self
                .consume_proof(&mut tx, &checked, Flow::Maintenance)
                .await?;
            self.admins
                .consume_restore_grant(&mut tx, approval, target, now)
                .await?;
            self.record(&mut tx, checked.credential, checked.factor)
                .await?;
            self.audit
                .append(
                    &mut tx,
                    AuditEntry::try_from(AuditInput {
                        id: event,
                        event_key: event,
                        actor: Some(Actor::Admin(target)),
                        action: Some(AuditAction::MaintenanceEnrollmentCompleted),
                        subject: Some(Subject::Admin(target)),
                        occurred_at: Some(now),
                        reason: Some(ReasonCode::AdminRecovery),
                        metadata: AuditMetadata::Factor(checked.factor.factor()),
                    })?,
                )
                .await
        }
        .await;
        if let Err(error) = result {
            self.uow.rollback(tx).await?;
            return Err(error);
        }
        self.uow.commit(tx).await
    }

    async fn consume_proof(
        &self,
        tx: &mut TxHandle,
        checked: &Verified,
        flow: Flow,
    ) -> Result<time::OffsetDateTime, DomainError> {
        let mut proof = checked.proof.clone();
        let now = locked_now(self.admins, self.clock, tx, &checked.admin).await?;
        proof.now = now;
        flow.authorize(
            self.admins,
            tx,
            &checked.admin,
            &proof,
            checked.factor.stage(),
        )
        .await?;
        if self.sessions.read_pending(tx, proof.clone()).await? != checked.pending {
            return Err(denied());
        }
        self.sessions.consume_pending(tx, proof).await?;
        Ok(now)
    }

    async fn record(
        &self,
        tx: &mut TxHandle,
        credential: CredentialRecord,
        factor: VerifiedFactor,
    ) -> Result<(), DomainError> {
        let id = credential.state().id();
        let epoch = credential.state().epoch();
        let revision = credential.state().revision();
        self.credentials.insert(tx, credential).await?;
        if let VerifiedFactor::Totp { step } = factor {
            self.credentials
                .accept_totp_step(tx, id, epoch, revision, step)
                .await?;
        }
        Ok(())
    }

    async fn snapshot(
        &self,
        proof: &PendingCheck,
        stage: AuthStage,
        flow: Flow,
    ) -> Result<(AdminState, PendingView, SecretBytes), DomainError> {
        let mut tx = self.uow.begin(flow.snapshot_mode()).await?;
        let result = async {
            let admin = self
                .admins
                .get(&mut tx, proof.binding.target)
                .await?
                .ok_or_else(denied)?;
            flow.authorize(self.admins, &mut tx, &admin, proof, stage)
                .await?;
            let pending = self.sessions.read_pending(&mut tx, proof.clone()).await?;
            let protected_state = self
                .sessions
                .verification_state(&mut tx, proof.clone())
                .await?;
            Ok((admin, pending, protected_state))
        }
        .await;
        match result {
            Ok(value) => {
                self.uow.commit(tx).await?;
                Ok(value)
            }
            Err(error) => {
                self.uow.rollback(tx).await?;
                Err(error)
            }
        }
    }
}

fn enrollment_metadata(admin: &AdminState, factor: Factor) -> Result<AuditMetadata, DomainError> {
    use crate::domain::admin_state::{Eligibility, EnrollmentPurpose};
    Ok(AuditMetadata::Enrollment {
        before: match admin.enrollment().ok_or_else(denied)?.purpose() {
            EnrollmentPurpose::Addition => Eligibility::Invited,
            EnrollmentPurpose::Recovery => Eligibility::Recovering,
        },
        after: Eligibility::Active,
        factor,
    })
}

fn registration_request(
    state: &AuthState,
    credential: CredentialId,
    policy: &SecurityPolicy,
) -> PasskeyStart {
    PasskeyStart {
        context: CeremonyContext {
            challenge: state.id(),
            binding: state.binding().clone(),
            credential: Some(credential),
            primary_verified_at: state.primary_verified_at(),
            created_at: state.created_at(),
            expires_at: state.expires_at(),
        },
        rp_id: policy.rp_id().into(),
        origin: policy.origin().into(),
        credentials: Vec::new(),
    }
}

fn enrollment_session(
    id: kernel::ids::SessionId,
    admin: &AdminState,
    now: time::OffsetDateTime,
    policy: &SecurityPolicy,
    factor: Factor,
) -> Result<crate::domain::session_state::SessionState, DomainError> {
    let state = crate::domain::session_state::SessionState::try_from(
        crate::domain::session_state::SessionInput {
            id,
            admin_id: admin.id(),
            epoch: admin.epoch(),
            primary_verified: true,
            factor: Some(factor),
            issued_at: now,
            expires_at: now
                .checked_add(
                    time::Duration::try_from(policy.session_absolute_ttl())
                        .map_err(|_| denied())?,
                )
                .ok_or_else(denied)?,
            idle_timeout: time::Duration::try_from(policy.session_idle_ttl())
                .map_err(|_| denied())?,
        },
    )?;
    let mut active = admin.clone();
    active.restore(admin.epoch())?;
    state.check_access(&active, now)?;
    Ok(state)
}

#[derive(Debug, Clone)]
pub struct FinishTotpEnrollmentInput {
    pub proof: PendingCheck,
    pub credential: CredentialId,
    pub code: SecretBytes,
}
pub struct FinishTotpEnrollment<'a> {
    pub uow: &'a dyn UnitOfWork,
    pub admins: &'a dyn AdminRepository,
    pub credentials: &'a dyn AdminCredentialRepository,
    pub sessions: &'a dyn SessionStore,
    pub audit: &'a dyn AuditRepository,
    pub authenticator: &'a dyn AdminAuthenticator,
    pub clock: &'a dyn Clock,
    pub ids: &'a dyn IdGenerator,
    pub policy: &'a SecurityPolicy,
}
impl FinishTotpEnrollment<'_> {
    /// # Errors
    /// Missing authority, stale/replayed proofs, rejected steps or failed audit grant no access.
    /// Unknown commit never returns a session capability.
    pub async fn execute(
        &self,
        input: FinishTotpEnrollmentInput,
    ) -> Result<CompletedEnrollment, DomainError> {
        let checked = self.verify(input, Flow::Ordinary).await?;
        self.finisher()
            .complete(checked, self.authenticator, self.policy)
            .await
    }

    /// # Errors
    /// Requires a matched TOTP step bound to the exact unspent restore approval.
    pub async fn finish_maintenance(
        &self,
        input: FinishTotpEnrollmentInput,
    ) -> Result<(), DomainError> {
        let checked = self.verify(input, Flow::Maintenance).await?;
        self.finisher().complete_maintenance(checked).await
    }

    fn finisher(&self) -> Finisher<'_> {
        Finisher {
            uow: self.uow,
            admins: self.admins,
            sessions: self.sessions,
            credentials: self.credentials,
            audit: self.audit,
            clock: self.clock,
            ids: self.ids,
        }
    }

    async fn verify(
        &self,
        mut input: FinishTotpEnrollmentInput,
        flow: Flow,
    ) -> Result<Verified, DomainError> {
        input.proof.now = self.clock.now().await?;
        let (admin, pending, envelope) = self
            .finisher()
            .snapshot(&input.proof, AuthStage::Totp, flow)
            .await?;
        let step = self
            .authenticator
            .verify_totp(TotpCheck {
                context: CeremonyContext {
                    challenge: pending.state.id(),
                    binding: pending.state.binding().clone(),
                    credential: Some(input.credential),
                    primary_verified_at: pending.state.primary_verified_at(),
                    created_at: pending.state.created_at(),
                    expires_at: pending.state.expires_at(),
                },
                envelope: envelope.clone(),
                code: input.code,
                now: self.clock.now().await?,
            })
            .await?;
        let credential = CredentialRecord::new(
            crate::domain::credential_state::CredentialState::new(
                input.credential,
                admin.id(),
                crate::domain::credential_state::CredentialKind::Totp,
                admin.epoch(),
                1,
            )?,
            CredentialMaterial::Totp { envelope },
        )?;
        Ok(Verified {
            proof: input.proof,
            admin,
            pending,
            credential,
            factor: VerifiedFactor::Totp { step },
        })
    }
}
