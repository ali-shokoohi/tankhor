//! T474: isolate ceremony sealing from timestamp persistence and browser verification.
#[path = "support/access.rs"]
mod access;

use std::sync::OnceLock;

use access::{CoordinatedAuthenticator, RealAccess, now, secret};
use admin::{
    application::{
        enrollment::{BeginPasskeyEnrollment, BeginPasskeyEnrollmentInput},
        invite_admin::{InviteAdmin, InviteAdminInput},
    },
    domain::{
        admin_state::{EnrollmentPurpose, SecurityEpoch},
        audit::ReasonCode,
        auth_state::{AuthBinding, AuthInput, AuthPurpose, AuthStage, AuthState, BindingDigest},
        secrets::SecretBytes,
    },
    ports::{
        admin_authenticator::{
            AdminAuthenticator, CeremonyContext, ProtectionContext, TokenPurpose,
        },
        session_store::{PendingCheck, PendingRecord, SessionStore},
    },
};
use infra_postgres::{session_store::PostgresSessionStore, unit_of_work::PostgresUnitOfWork};
use kernel::{
    error::ErrorCode,
    ports::unit_of_work::{TransactionMode, UnitOfWork},
};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use testkit::fixtures::database::FixtureDatabase;
use time::Duration;

async fn seed_primary(access: &RealAccess) -> PendingCheck {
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
    let primary_at = now() + Duration::microseconds(12_345);
    let proof = PendingCheck {
        reference: BindingDigest::new([5; 32]),
        binding: AuthBinding {
            target,
            browser: BindingDigest::new([3; 32]),
            session: "019a53a0-0000-7000-8000-000000000602".parse().unwrap(),
            purpose: AuthPurpose::Enrollment(EnrollmentPurpose::Addition),
            stage: AuthStage::PrimaryVerified,
            epoch: SecurityEpoch::new(0),
            credential_revision: None,
        },
        now: primary_at,
    };
    let primary = PendingRecord::new(
        proof.reference.clone(),
        AuthState::try_from(AuthInput {
            id: "019a53a0-0000-7000-8000-000000000601".parse().unwrap(),
            binding: proof.binding.clone(),
            primary_verified_at: Some(primary_at),
            created_at: primary_at,
            // Leave room for the service's 60 s ceremony TTL to determine both precision cases.
            expires_at: primary_at + Duration::minutes(2),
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
    proof
}

struct Sample {
    sent: CeremonyContext,
    loaded: CeremonyContext,
    envelope: SecretBytes,
}

async fn begin_and_reload(access: &RealAccess, nanos: u32) -> Sample {
    let proof = seed_primary(access).await;
    let instant = now().replace_nanosecond(nanos).unwrap();
    access.clock.set(instant);
    let start = OnceLock::new();
    let observer = CoordinatedAuthenticator::observe_passkey_start(&access.authenticator, &start);
    let options = BeginPasskeyEnrollment {
        uow: &access.uow,
        admins: &access.admins,
        sessions: &access.sessions,
        audit: &access.audit,
        authenticator: &observer,
        clock: &access.clock,
        ids: &access.ids,
        policy: &access.policy,
    }
    .execute(BeginPasskeyEnrollmentInput { proof })
    .await
    .unwrap();
    let reference = access
        .authenticator
        .token_digest(TokenPurpose::Ceremony, options.token)
        .await
        .unwrap();
    let check = PendingCheck {
        reference,
        binding: options.binding,
        now: instant,
    };
    let reader = PostgresUnitOfWork::new(access.database.connect_runtime_pool(1).await.unwrap());
    let sessions = PostgresSessionStore::new(reader.clone());
    let mut tx = reader.begin(TransactionMode::ReadOnly).await.unwrap();
    let state = sessions
        .read_pending(&mut tx, check.clone())
        .await
        .unwrap()
        .state;
    let envelope = sessions.verification_state(&mut tx, check).await.unwrap();
    reader.commit(tx).await.unwrap();
    reader.pool().close().await;
    Sample {
        sent: start.into_inner().unwrap(),
        loaded: CeremonyContext {
            challenge: state.id(),
            credential: Some(options.credential),
            binding: state.binding().clone(),
            primary_verified_at: state.primary_verified_at(),
            created_at: state.created_at(),
            expires_at: state.expires_at(),
        },
        envelope,
    }
}

async fn open(
    access: &RealAccess,
    ctx: &CeremonyContext,
    envelope: &SecretBytes,
) -> Result<(), ErrorCode> {
    access
        .authenticator
        .unprotect(ProtectionContext::Ceremony(ctx.clone()), envelope.clone())
        .await
        .map(|state| assert!(!state.expose().is_empty()))
        .map_err(kernel::error::DomainError::code)
}

async fn fixture(pool: PgPoolOptions, options: PgConnectOptions) -> RealAccess {
    let db = FixtureDatabase::connect(pool, options).await.unwrap();
    db.verify_migrated_and_role_separation().await.unwrap();
    RealAccess::connect(db).await
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn a_original_context_opens_real_state_and_rejects_rebinding_and_tamper(
    pool: PgPoolOptions,
    options: PgConnectOptions,
) {
    let access = fixture(pool, options).await;
    let sample = begin_and_reload(&access, 123_456_789).await;
    assert_eq!(open(&access, &sample.sent, &sample.envelope).await, Ok(()));
    let mut rebound = sample.sent.clone();
    rebound.binding.browser = BindingDigest::new([9; 32]);
    assert_eq!(
        open(&access, &rebound, &sample.envelope).await,
        Err(ErrorCode::AuthenticationRequired)
    );
    for change in [0, 1, 2] {
        let mut altered = sample.sent.clone();
        match change {
            0 => altered.primary_verified_at += Duration::NANOSECOND,
            1 => altered.created_at += Duration::NANOSECOND,
            _ => altered.expires_at += Duration::NANOSECOND,
        }
        assert_eq!(
            open(&access, &altered, &sample.envelope).await,
            Err(ErrorCode::AuthenticationRequired)
        );
    }
    let mut damaged = sample.envelope.expose().to_vec();
    *damaged.last_mut().unwrap() ^= 1;
    assert_eq!(
        open(&access, &sample.sent, &SecretBytes::new(damaged)).await,
        Err(ErrorCode::AuthenticationRequired)
    );
    access.close().await;
}

fn timestamp_ns(ctx: &CeremonyContext) -> [i128; 3] {
    [ctx.primary_verified_at, ctx.created_at, ctx.expires_at]
        .map(time::OffsetDateTime::unix_timestamp_nanos)
}

async fn check_round_trip(pool: PgPoolOptions, options: PgConnectOptions, nanos: u32) {
    let access = fixture(pool, options).await;
    let sample = begin_and_reload(&access, nanos).await;
    let control = open(&access, &sample.sent, &sample.envelope).await;
    let persisted = open(&access, &sample.loaded, &sample.envelope).await;
    access.close().await;
    assert!(
        sample.sent.binding == sample.loaded.binding
            && sample.sent.challenge == sample.loaded.challenge
            && sample.sent.credential == sample.loaded.credential,
        "non-time binding changed"
    );
    let sent = timestamp_ns(&sample.sent);
    let loaded = timestamp_ns(&sample.loaded);
    let expected_created = now().replace_nanosecond(nanos / 1_000 * 1_000).unwrap();
    let expected = [
        now() + Duration::microseconds(12_345),
        expected_created,
        expected_created + Duration::MINUTE,
    ]
    .map(time::OffsetDateTime::unix_timestamp_nanos);
    assert!(
        sent == expected && loaded == expected && control.is_ok() && persisted.is_ok(),
        "[primary, created, expires] unix ns: expected={expected:?}, before_seal={sent:?}, independent_read={loaded:?}; original_unprotect={control:?}, reloaded_unprotect={persisted:?}"
    );
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn b_exact_microsecond_enrollment_round_trips(
    pool: PgPoolOptions,
    options: PgConnectOptions,
) {
    check_round_trip(pool, options, 123_456_000).await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn c_submicrosecond_enrollment_round_trips(pool: PgPoolOptions, options: PgConnectOptions) {
    check_round_trip(pool, options, 123_456_789).await;
}
