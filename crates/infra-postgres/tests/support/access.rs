#![allow(dead_code)]

#[path = "access_harness.rs"]
mod harness;
use admin::{
    application::{
        passkey::{BeginPasskey, BeginPasskeyInput, FinishPasskeyInput},
        request_admin_otp::{RequestAdminOtp, RequestOtp},
        totp::FinishTotpInput,
    },
    domain::{
        admin_state::{AdminState, Eligibility, SecurityEpoch},
        audit::Factor,
        auth_state::{AuthBinding, AuthInput, AuthPurpose, AuthStage, AuthState, BindingDigest},
        credential_state::{CredentialKind, CredentialState},
        secrets::SecretBytes,
        session_state::{SessionInput, SessionState},
    },
    ports::{
        admin_authenticator::{
            AdminAuthenticator, CeremonyContext, PasskeyFinish, PasskeyStart, TokenPurpose,
            TotpCredentialBinding,
        },
        admin_credential_repository::{
            AdminCredentialRepository, CredentialMaterial, CredentialRecord,
        },
        admin_repository::{AdminRepository, IdentityDigest},
        session_store::{PendingCheck, PendingRecord, SessionRecord, SessionStore},
    },
};
pub use harness::*;
use infra_auth::{
    admin_authenticator::totp_credential_aad, envelopes::EnvelopeCipher, totp::TotpEngine,
};
use kernel::{
    ids::{AdminId, ChallengeId, CredentialId, SessionId},
    ports::unit_of_work::{TransactionMode, UnitOfWork},
};
use sqlx::Row;
use std::str::FromStr;
use time::Duration;
const PHONE: &str = "+989120000001";
pub fn admin_id() -> AdminId {
    AdminId::from_str("019a53a0-0000-7000-8000-000000000001").unwrap()
}

pub fn actor_id() -> AdminId {
    AdminId::from_str("019a53a0-0000-7000-8000-000000000101").unwrap()
}

pub fn credential_id() -> CredentialId {
    CredentialId::from_str("019a53a0-0000-7000-8000-000000000002").unwrap()
}

pub fn active_admin() -> AdminState {
    AdminState::new(admin_id(), Eligibility::Active, SecurityEpoch::new(0))
}

pub fn active_actor() -> AdminState {
    AdminState::new(actor_id(), Eligibility::Active, SecurityEpoch::new(0))
}

impl RealAccess {
    pub async fn seed_admin(&self, admin: &AdminState) {
        let identity = self
            .authenticator
            .identity_digest(secret(PHONE))
            .await
            .unwrap();
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        self.admins
            .invite(&mut tx, admin.clone(), identity)
            .await
            .unwrap();
        self.uow.commit(tx).await.unwrap();
    }

    pub async fn request_otp(
        &self,
        sms: &SmsFixture,
        admin: &AdminState,
    ) -> (ChallengeId, SecretBytes) {
        let service = RequestAdminOtp {
            uow: &self.uow,
            admins: &self.admins,
            rates: &self.rates,
            otps: &self.otps,
            audits: &self.audit,
            authenticator: &self.authenticator,
            clock: &self.clock,
            ids: &self.ids,
            primary: &sms.primary,
            secondary: &sms.secondary,
            policy: &self.policy,
        };
        let before = sms.server.received_requests().await.unwrap().len();
        service
            .execute(RequestOtp {
                phone: secret("09120000001"),
                browser: BindingDigest::new([7; 32]),
                origin: BindingDigest::new([8; 32]),
                purpose: AuthPurpose::SignIn,
                predecessor: None,
            })
            .await
            .unwrap();
        assert_eq!(sms.server.received_requests().await.unwrap().len(), before);
        assert!(service.process_one().await.unwrap());
        let requests = sms.server.received_requests().await.unwrap();
        let request = requests
            .iter()
            .find(|request| request.url.path().contains("/verify/lookup.json"))
            .expect("Kavenegar request must reach wiremock");
        let body = std::str::from_utf8(&request.body).unwrap();
        let code = body
            .split('&')
            .find_map(|field| field.strip_prefix("token="))
            .expect("provider form must contain the OTP")
            .to_owned();
        let row = sqlx::query("SELECT id FROM admin_otp_challenges WHERE admin_id = $1")
            .bind(admin.id().as_uuid())
            .fetch_one(self.uow.pool())
            .await
            .unwrap();
        let id = ChallengeId::try_new(row.get::<uuid::Uuid, _>("id")).unwrap();
        (id, secret(&code))
    }

    pub async fn register_passkey(&self, admin: &AdminState) -> CredentialRecord {
        let context = CeremonyContext {
            challenge: ChallengeId::from_str("019a53a0-0000-7000-8000-000000000201").unwrap(),
            binding: AuthBinding {
                target: admin.id(),
                browser: BindingDigest::new([3; 32]),
                session: SessionId::from_str("019a53a0-0000-7000-8000-000000000202").unwrap(),
                purpose: AuthPurpose::SignIn,
                stage: AuthStage::Passkey,
                epoch: admin.epoch(),
                credential_revision: Some(1),
            },
            credential: Some(credential_id()),
            primary_verified_at: now(),
            created_at: now(),
            expires_at: now() + Duration::MINUTE,
        };
        let request = PasskeyStart {
            context,
            rp_id: self.policy.rp_id().into(),
            origin: self.policy.origin().into(),
            credentials: Vec::new(),
        };
        let challenge = self
            .authenticator
            .begin_passkey(request.clone())
            .await
            .unwrap();
        let response = passkey_response("register", &challenge.public_options, 0);
        let verified = self
            .authenticator
            .finish_passkey(PasskeyFinish {
                request,
                protected_state: challenge.protected_state,
                response,
                now: now(),
            })
            .await
            .unwrap();
        CredentialRecord::new(
            CredentialState::new(
                credential_id(),
                admin.id(),
                CredentialKind::Passkey,
                admin.epoch(),
                1,
            )
            .unwrap(),
            CredentialMaterial::Passkey {
                credential_id: verified.credential_id,
                credential: verified.credential,
            },
        )
        .unwrap()
    }

    pub async fn insert_credential(&self, credential: &CredentialRecord) {
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        self.credentials
            .insert(&mut tx, credential.clone())
            .await
            .unwrap();
        self.uow.commit(tx).await.unwrap();
    }

    pub async fn prepare_recovery_actor(&self) -> BindingDigest {
        let actor = active_actor();
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        self.admins
            .invite(&mut tx, actor.clone(), IdentityDigest::new([90; 32]))
            .await
            .unwrap();
        let token = self
            .authenticator
            .issue_token(TokenPurpose::Session)
            .await
            .unwrap();
        let digest = self
            .authenticator
            .token_digest(TokenPurpose::Session, token)
            .await
            .unwrap();
        self.sessions
            .insert(
                &mut tx,
                SessionRecord {
                    digest: digest.clone(),
                    state: SessionState::try_from(SessionInput {
                        id: SessionId::from_str("019a53a0-0000-7000-8000-000000000501").unwrap(),
                        admin_id: actor.id(),
                        epoch: actor.epoch(),
                        primary_verified: true,
                        factor: Some(Factor::Passkey),
                        issued_at: now(),
                        expires_at: now() + Duration::minutes(5),
                        idle_timeout: self.policy.session_idle_ttl().try_into().unwrap(),
                    })
                    .unwrap(),
                },
            )
            .await
            .unwrap();
        self.uow.commit(tx).await.unwrap();
        digest
    }

    pub async fn admin_epoch(&self, id: AdminId) -> u64 {
        sqlx::query_scalar::<_, String>("SELECT security_epoch::text FROM admins WHERE id = $1")
            .bind(id.as_uuid())
            .fetch_one(self.uow.pool())
            .await
            .unwrap()
            .parse()
            .unwrap()
    }

    pub async fn credential_is_revoked(&self, id: CredentialId) -> bool {
        sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM admin_credentials WHERE id = $1")
            .bind(id.as_uuid())
            .fetch_one(self.uow.pool())
            .await
            .unwrap()
    }

    pub async fn prepare_passkey_login(&self) -> FinishPasskeyInput {
        let admin = active_admin();
        self.seed_admin(&admin).await;
        self.insert_credential(&self.register_passkey(&admin).await)
            .await;
        let binding = AuthBinding {
            target: admin.id(),
            browser: BindingDigest::new([3; 32]),
            session: SessionId::from_str("019a53a0-0000-7000-8000-000000000302").unwrap(),
            purpose: AuthPurpose::SignIn,
            stage: AuthStage::PrimaryVerified,
            epoch: admin.epoch(),
            credential_revision: None,
        };
        let pending = PendingRecord::new(
            BindingDigest::new([5; 32]),
            AuthState::try_from(AuthInput {
                id: ChallengeId::from_str("019a53a0-0000-7000-8000-000000000301").unwrap(),
                binding,
                primary_verified_at: Some(now()),
                created_at: now(),
                expires_at: now() + Duration::MINUTE,
            })
            .unwrap(),
            None,
            None,
        )
        .unwrap();
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        self.sessions
            .create_pending(&mut tx, pending)
            .await
            .unwrap();
        self.uow.commit(tx).await.unwrap();
        let started = BeginPasskey {
            uow: &self.uow,
            admins: &self.admins,
            credentials: &self.credentials,
            sessions: &self.sessions,
            authenticator: &self.authenticator,
            clock: &self.clock,
            ids: &self.ids,
            policy: &self.policy,
        }
        .execute(BeginPasskeyInput {
            proof: PendingCheck {
                reference: BindingDigest::new([5; 32]),
                binding: AuthBinding {
                    target: admin.id(),
                    browser: BindingDigest::new([3; 32]),
                    session: SessionId::from_str("019a53a0-0000-7000-8000-000000000302").unwrap(),
                    purpose: AuthPurpose::SignIn,
                    stage: AuthStage::PrimaryVerified,
                    epoch: admin.epoch(),
                    credential_revision: None,
                },
                now: now(),
            },
            credential: credential_id(),
        })
        .await
        .unwrap();
        let response = passkey_response("assert", &started.public_options, 1);
        let reference = self
            .authenticator
            .token_digest(TokenPurpose::Ceremony, started.token)
            .await
            .unwrap();
        FinishPasskeyInput {
            proof: PendingCheck {
                reference,
                binding: started.binding,
                now: now(),
            },
            credential: credential_id(),
            response,
        }
    }

    pub async fn prepare_totp_login(&self) -> (FinishTotpInput, u64) {
        let admin = active_admin();
        self.seed_admin(&admin).await;
        let binding = AuthBinding {
            target: admin.id(),
            browser: BindingDigest::new([3; 32]),
            session: SessionId::from_str("019a53a0-0000-7000-8000-000000000402").unwrap(),
            purpose: AuthPurpose::SignIn,
            stage: AuthStage::PrimaryVerified,
            epoch: admin.epoch(),
            credential_revision: None,
        };
        let challenge = ChallengeId::from_str("019a53a0-0000-7000-8000-000000000401").unwrap();
        let pending = PendingRecord::new(
            BindingDigest::new([11; 32]),
            AuthState::try_from(AuthInput {
                id: challenge,
                binding: binding.clone(),
                primary_verified_at: Some(now()),
                created_at: now(),
                expires_at: now() + Duration::MINUTE,
            })
            .unwrap(),
            None,
            None,
        )
        .unwrap();
        let mut ceremony_binding = binding.clone();
        ceremony_binding.stage = AuthStage::Totp;
        ceremony_binding.credential_revision = Some(1);
        let context = CeremonyContext {
            challenge,
            binding: ceremony_binding,
            credential: Some(credential_id()),
            primary_verified_at: now(),
            created_at: now(),
            expires_at: now() + Duration::MINUTE,
        };
        let enrollment = self
            .authenticator
            .begin_totp(context.clone())
            .await
            .unwrap();
        let secret = EnvelopeCipher::new([41; 32])
            .open(
                KEY_ID,
                &totp_credential_aad(&TotpCredentialBinding::try_from(&context).unwrap()),
                &enrollment.envelope,
            )
            .unwrap();
        let engine = TotpEngine::new();
        let code = engine.current_code(&secret, now()).unwrap();
        let step = engine.verify(&secret, &code, now()).unwrap();
        self.insert_credential(
            &CredentialRecord::new(
                CredentialState::new(
                    credential_id(),
                    admin.id(),
                    CredentialKind::Totp,
                    admin.epoch(),
                    1,
                )
                .unwrap(),
                CredentialMaterial::Totp {
                    envelope: enrollment.envelope,
                },
            )
            .unwrap(),
        )
        .await;
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        self.sessions
            .create_pending(&mut tx, pending)
            .await
            .unwrap();
        self.uow.commit(tx).await.unwrap();
        (
            FinishTotpInput {
                proof: PendingCheck {
                    reference: BindingDigest::new([11; 32]),
                    binding,
                    now: now(),
                },
                credential: credential_id(),
                code,
            },
            step,
        )
    }

    pub async fn last_totp_step(&self, id: CredentialId) -> Option<u64> {
        self.database.last_totp_step(id).await.unwrap()
    }

    pub async fn live_pending_count(&self) -> i64 {
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM admin_session_states
             WHERE consumed_at IS NULL AND superseded_at IS NULL AND revoked_at IS NULL",
        )
        .fetch_one(self.uow.pool())
        .await
        .unwrap()
    }

    pub async fn credential_revision(&self, id: CredentialId) -> u64 {
        sqlx::query_scalar::<_, String>(
            "SELECT credential_revision::text FROM admin_credentials WHERE id = $1",
        )
        .bind(id.as_uuid())
        .fetch_one(self.uow.pool())
        .await
        .unwrap()
        .parse()
        .unwrap()
    }

    pub async fn session_count(&self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM admin_sessions")
            .fetch_one(self.uow.pool())
            .await
            .unwrap()
    }

    pub async fn audit_count(&self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM audit_log")
            .fetch_one(self.uow.pool())
            .await
            .unwrap()
    }

    pub async fn active_credential_count(&self, admin: AdminId) -> i64 {
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM admin_credentials WHERE admin_id = $1 AND revoked_at IS NULL",
        )
        .bind(admin.as_uuid())
        .fetch_one(self.uow.pool())
        .await
        .unwrap()
    }

    pub async fn install_audit_rejection(&self) {
        self.database.install_audit_rejection().await.unwrap();
    }
    pub async fn remove_audit_rejection(&self) {
        self.database.remove_audit_rejection().await.unwrap();
    }
    pub async fn otp_count(&self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM admin_otp_challenges")
            .fetch_one(self.uow.pool())
            .await
            .unwrap()
    }
}
