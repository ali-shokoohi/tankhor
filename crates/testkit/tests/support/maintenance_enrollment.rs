//! Obtain the primary proof through restore apply and the private OTP service.
use admin::{
    application::{
        maintenance_otp::{MaintenanceOtp, ProtectedMaintenanceSender},
        restore_authorize_enrollment::RestoreAuthorizeEnrollment,
    },
    domain::{
        admin_state::{AdminState, Eligibility, SecurityEpoch},
        audit::{Actor, AuditAction, AuditMetadata, Factor, ReasonCode, Subject},
        auth_state::{AuthPurpose, BindingDigest},
        secrets::SecretBytes,
        security_policy::SecurityPolicy,
    },
    ports::{
        admin_authenticator::{AdminAuthenticator, TokenPurpose},
        admin_repository::{AdminRepository, RestoreClaim},
        otp_challenge_repository::SubmissionCategory,
        session_store::PendingCheck,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::AdminId,
    ports::unit_of_work::{TransactionMode, UnitOfWork},
};
use testkit::fakes::{
    admin_authenticator::FakeAdminAuthenticator,
    admin_repository::FakeAdminRepository,
    audit_repository::FakeAuditRepository,
    clock::FixedClock,
    id_generator::SequenceIdGenerator,
    otp_challenge_repository::FakeOtpChallengeRepository,
    rate_limit_repository::FakeRateLimitRepository,
    session_store::FakeSessionStore,
    sms_sender::FakeSmsSender,
    store::{FakeState, FakeStore},
    unit_of_work::FakeUnitOfWork,
};
use time::{Duration, OffsetDateTime};

pub const APPROVAL: [u8; 16] = [17; 16];

pub fn invalidate(scenario: &str, store: &FakeStore, clock: &FixedClock, target: AdminId) -> bool {
    match scenario {
        "maintenance_expired" => clock.advance(Duration::seconds(40)),
        "maintenance_epoch" => store.seed(|s| {
            let admin = s.admins.get_mut(&target).unwrap();
            admin
                .invalidate(
                    admin.epoch(),
                    admin.epoch().advance().unwrap(),
                    admin::domain::admin_state::Invalidation::Deactivate,
                )
                .unwrap();
        }),
        _ => return false,
    }
    true
}

pub async fn proof(
    store: &FakeStore,
    crypto: &FakeAdminAuthenticator,
    ids: &SequenceIdGenerator,
    policy: &SecurityPolicy,
    now: OffsetDateTime,
    target: AdminId,
) -> PendingCheck {
    let restored_lookup = SecretBytes::new(b"+989120000001".to_vec());
    let destination = SecretBytes::new(b"+989120000002".to_vec());
    let old_identity = crypto.identity_digest(restored_lookup).await.unwrap();
    let contact = crypto.identity_digest(destination.clone()).await.unwrap();
    assert_ne!(old_identity, contact);
    store.seed(|s| {
        s.admins.insert(
            target,
            AdminState::new(target, Eligibility::Deactivated, SecurityEpoch::new(7)),
        );
        s.admin_identities.insert(*old_identity.as_bytes(), target);
    });
    let claim = RestoreClaim {
        approval: APPROVAL,
        generation: [18; 16],
        database: [19; 16],
        consumption: [20; 16],
        target,
        identity: *contact.as_bytes(),
        digest: [21; 32],
        coordinator: "019a53a0-0000-7000-8000-000000000090".parse().unwrap(),
        issued_at: now,
        expires_at: now + Duration::seconds(40),
    };
    let uow = FakeUnitOfWork::new(store.clone());
    let admins = FakeAdminRepository::new(store.clone());
    let audits = FakeAuditRepository::new(store.clone());
    let clock = FixedClock::new(now);
    let verify_evidence = |raw: &[u8]| {
        if raw == b"approved fixture" {
            Ok(claim.clone())
        } else {
            Err(DomainError::forbidden(ErrorCode::PermissionDenied))
        }
    };
    assert!(
        RestoreAuthorizeEnrollment::new(&uow, &admins, &audits)
            .with_authority(&verify_evidence, &clock, ids)
            .execute(target, Some(b"approved fixture"))
            .await
            .unwrap()
    );
    let transport = FakeSmsSender::new(vec![SubmissionCategory::Accepted]);
    let sender = ProtectedMaintenanceSender::new(claim.clone(), destination.clone(), &transport);
    let otp = MaintenanceOtp {
        uow: &uow,
        admins: &admins,
        rates: &FakeRateLimitRepository::new(store.clone()),
        otps: &FakeOtpChallengeRepository::new(store.clone()),
        sessions: &FakeSessionStore::new(store.clone()),
        audits: &audits,
        authenticator: crypto,
        clock: &clock,
        ids,
        policy,
        sender: &sender,
    };
    let browser = BindingDigest::new([31; 32]);
    let origin = BindingDigest::new([32; 32]);
    otp.request(&claim, browser.clone(), origin.clone(), None)
        .await
        .unwrap();
    let messages = transport.captured();
    let [sms] = messages.as_slice() else {
        panic!("expected one maintenance OTP submission")
    };
    assert_eq!(sms.recipient, destination);
    let primary = otp
        .verify(&claim, browser, origin, sms.code.clone())
        .await
        .unwrap();
    assert_eq!(primary.binding.purpose, AuthPurpose::Maintenance(APPROVAL));
    PendingCheck {
        reference: crypto
            .token_digest(TokenPurpose::PrimaryProof, primary.token)
            .await
            .unwrap(),
        binding: primary.binding,
        now,
    }
}

pub async fn grant_live(store: &FakeStore, target: AdminId, now: OffsetDateTime) -> bool {
    let uow = FakeUnitOfWork::new(store.clone());
    let mut tx = uow.begin(TransactionMode::ReadWrite).await.unwrap();
    let live = FakeAdminRepository::new(store.clone())
        .live_restore_grant(&mut tx, APPROVAL, target, now)
        .await
        .is_ok();
    uow.rollback(tx).await.unwrap();
    live
}

/// Simulate a different transaction winning the grant after primary verification.
pub async fn spend(store: &FakeStore, target: AdminId, now: OffsetDateTime) {
    let uow = FakeUnitOfWork::new(store.clone());
    let mut tx = uow.begin(TransactionMode::ReadWrite).await.unwrap();
    FakeAdminRepository::new(store.clone())
        .consume_restore_grant(&mut tx, APPROVAL, target, now)
        .await
        .unwrap();
    uow.commit(tx).await.unwrap();
}

pub fn assert_unchanged(before: &FakeState, after: &FakeState) {
    assert_eq!(after.admins, before.admins);
    assert_eq!(after.admin_pending, before.admin_pending);
    assert_eq!(after.admin_credentials, before.admin_credentials);
    assert_eq!(after.admin_sessions, before.admin_sessions);
    assert_eq!(after.audit_entries, before.audit_entries);
}

pub fn assert_completed(
    before: &FakeState,
    after: &FakeState,
    target: AdminId,
    factor: Factor,
    now: OffsetDateTime,
) {
    assert_eq!(after.admins, before.admins);
    assert_ne!(after.admin_pending, before.admin_pending);
    assert_eq!(
        after.admins[&target].eligibility(),
        Eligibility::Deactivated
    );
    assert!(after.admin_sessions.is_empty());
    assert_eq!(
        after.admin_credentials.len(),
        before.admin_credentials.len() + 1
    );
    assert_eq!(after.audit_entries.len(), before.audit_entries.len() + 1);
    let events: Vec<_> = after
        .audit_entries
        .values()
        .filter(|e| e.action() == AuditAction::MaintenanceEnrollmentCompleted)
        .collect();
    let [event] = events.as_slice() else {
        panic!("expected exactly one maintenance completion")
    };
    assert_eq!(event.actor(), Actor::Admin(target));
    assert_eq!(event.subject(), Subject::Admin(target));
    assert_eq!(event.reason(), ReasonCode::AdminRecovery);
    assert_eq!(event.metadata(), &AuditMetadata::Factor(factor));
    assert_eq!(event.occurred_at(), now);
}
