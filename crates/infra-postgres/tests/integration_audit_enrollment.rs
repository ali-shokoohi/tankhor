//! T423: real confirmed passkey enrollment and safe audit commit atomically.
#[path = "support/access.rs"]
mod access;

use access::{RealAccess, now, passkey_response, secret};
use admin::{
    application::{
        enrollment::{
            BeginPasskeyEnrollment, BeginPasskeyEnrollmentInput, FinishPasskeyEnrollment,
            FinishPasskeyEnrollmentInput,
        },
        invite_admin::{InviteAdmin, InviteAdminInput},
    },
    domain::{
        admin_state::{Eligibility, EnrollmentPurpose},
        audit::{Actor, AuditAction, AuditMetadata, Factor, ReasonCode, Subject},
        auth_state::{AuthBinding, AuthInput, AuthPurpose, AuthStage, AuthState, BindingDigest},
    },
    ports::{
        admin_authenticator::{AdminAuthenticator, TokenPurpose},
        session_store::{PendingCheck, PendingRecord, SessionStore},
    },
};
use kernel::ports::unit_of_work::{TransactionMode, UnitOfWork};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::fixtures::database::FixtureDatabase;
use time::Duration;

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn audit_enrollment_matches_committed_action(
    admin_pool_options: PgPoolOptions,
    admin_options: PgConnectOptions,
) {
    let database = FixtureDatabase::connect(admin_pool_options, admin_options)
        .await
        .unwrap();
    let access = RealAccess::connect(database).await;
    let actor = access.prepare_recovery_actor().await;
    let target = InviteAdmin {
        uow: &access.uow,
        admins: &access.admins,
        sessions: &access.sessions,
        audit: &access.audit,
        authenticator: &access.authenticator,
        clock: &access.clock,
        ids: &access.ids,
        policy: &access.policy,
    }
    .execute(InviteAdminInput {
        actor,
        phone: secret("+989120000002"),
        reason: Some(ReasonCode::AdminAddition),
    })
    .await
    .unwrap();
    let binding = AuthBinding {
        target,
        browser: BindingDigest::new([3; 32]),
        session: "019a53a0-0000-7000-8000-000000000602".parse().unwrap(),
        purpose: AuthPurpose::Enrollment(EnrollmentPurpose::Addition),
        stage: AuthStage::PrimaryVerified,
        epoch: admin::domain::admin_state::SecurityEpoch::new(0),
        credential_revision: None,
    };
    let primary = PendingRecord::new(
        BindingDigest::new([5; 32]),
        AuthState::try_from(AuthInput {
            id: "019a53a0-0000-7000-8000-000000000601".parse().unwrap(),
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
    let mut tx = access.uow.begin(TransactionMode::ReadWrite).await.unwrap();
    access
        .sessions
        .create_pending(&mut tx, primary)
        .await
        .unwrap();
    access.uow.commit(tx).await.unwrap();
    let started = BeginPasskeyEnrollment {
        uow: &access.uow,
        admins: &access.admins,
        sessions: &access.sessions,
        audit: &access.audit,
        authenticator: &access.authenticator,
        clock: &access.clock,
        ids: &access.ids,
        policy: &access.policy,
    }
    .execute(BeginPasskeyEnrollmentInput {
        proof: PendingCheck {
            reference: BindingDigest::new([5; 32]),
            binding,
            now: now(),
        },
    })
    .await
    .unwrap();
    let reference = access
        .authenticator
        .token_digest(TokenPurpose::Ceremony, started.token)
        .await
        .unwrap();
    let input = FinishPasskeyEnrollmentInput {
        proof: PendingCheck {
            reference,
            binding: started.binding,
            now: now(),
        },
        credential: started.credential,
        response: passkey_response("register", &started.public_options, 0),
    };
    let service = FinishPasskeyEnrollment {
        uow: &access.uow,
        admins: &access.admins,
        credentials: &access.credentials,
        sessions: &access.sessions,
        audit: &access.audit,
        authenticator: &access.authenticator,
        clock: &access.clock,
        ids: &access.ids,
        policy: &access.policy,
    };
    access.install_audit_rejection().await;
    assert!(service.execute(input.clone()).await.is_err());
    assert_eq!(access.active_credential_count(target).await, 0);
    assert_eq!(access.session_count().await, 1);
    assert_eq!(access.audit_count().await, 2);
    assert!(
        access
            .audit_entries(AuditAction::EnrollmentConfirmed)
            .await
            .is_empty()
    );

    access.remove_audit_rejection().await;
    service.execute(input).await.unwrap();
    assert_eq!(access.active_credential_count(target).await, 1);
    assert_eq!(access.session_count().await, 2);
    let entries = access.audit_entries(AuditAction::EnrollmentConfirmed).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.actor(), Actor::Admin(target));
    assert_eq!(entry.subject(), Subject::Admin(target));
    assert_eq!(entry.occurred_at(), now());
    assert_eq!(entry.reason(), ReasonCode::Authentication);
    assert_eq!(
        entry.metadata(),
        &AuditMetadata::Enrollment {
            before: Eligibility::Invited,
            after: Eligibility::Active,
            factor: Factor::Passkey,
        }
    );
    assert_eq!(access.audit_count().await, 3);
    let safe = format!("{entry:?}");
    for canary in [
        "091200000002",
        "+989120000002",
        "credential",
        "assertion",
        "secret",
    ] {
        assert!(!safe.contains(canary));
    }
    access.close().await;
}
