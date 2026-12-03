//! Callable port boundaries only; service interactions have independent drivers.

use identity::ports::{
    AccountRepository, BindingDigest, ChangeProof, ChangeProofId, IdentityAuditEvent,
    IdentityAuditRepository, IdentityCrypto, MockAccountRepository, MockIdentityAuditRepository,
    MockIdentityCrypto, MockOriginRepository, MockOtpRepository, MockRateLimiter,
    MockSessionRepository, MockSmsSender, NetworkRateKey, OperationKey, OriginDisposition,
    OriginRepository, OtpBinding, OtpCode, OtpRepository, PhoneNumber, PhoneRateKey, RateCharge,
    RateLimiter, RatePolicy, RatePurpose, ReviewedApproval, ReviewedApprovalId, SessionDigest,
    SessionRepository, SmsSender, SubmissionOutcome, UserOtpSms,
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{AccountId, DeletionRequestId, SessionId, UserChallengeId, UserSessionId},
    ports::{
        id_generator::{IdGenerator, MockIdGenerator},
        unit_of_work::{StoreId, TransactionMode, TxHandle},
    },
};
use std::num::NonZeroU32;
use time::{Duration, OffsetDateTime};

const ID: &str = "019a53a0-0000-7000-8000-000000000001";
const REFUSED: DomainError = DomainError::conflict(ErrorCode::StaleRevision);

fn tx() -> TxHandle {
    TxHandle::new(StoreId::new(), TransactionMode::ReadWrite, ())
}

#[test]
fn user_ids_are_checked_and_distinct_from_console_ids() {
    let account: AccountId = ID.parse().unwrap();
    let session: UserSessionId = ID.parse().unwrap();
    let console: SessionId = ID.parse().unwrap();
    let challenge: UserChallengeId = ID.parse().unwrap();
    let deletion: DeletionRequestId = ID.parse().unwrap();
    assert_eq!(session.as_uuid(), console.as_uuid());
    let ids = [
        std::any::TypeId::of::<AccountId>(),
        std::any::TypeId::of::<UserSessionId>(),
        std::any::TypeId::of::<SessionId>(),
        std::any::TypeId::of::<UserChallengeId>(),
        std::any::TypeId::of::<DeletionRequestId>(),
    ];
    assert_eq!(
        ids.into_iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        5
    );
    for formatted in [
        account.to_string(),
        session.to_string(),
        challenge.to_string(),
        deletion.to_string(),
    ] {
        assert_eq!(formatted, ID);
    }
    let nil = "00000000-0000-0000-0000-000000000000";
    assert!(nil.parse::<AccountId>().is_err());
    assert!(nil.parse::<UserSessionId>().is_err());
    assert!(nil.parse::<UserChallengeId>().is_err());
    assert!(nil.parse::<DeletionRequestId>().is_err());
}

#[tokio::test]
async fn id_generator_returns_distinct_types_and_propagates_failures() {
    let account: AccountId = ID.parse().unwrap();
    let session: UserSessionId = ID.parse().unwrap();
    let challenge: UserChallengeId = ID.parse().unwrap();
    let deletion: DeletionRequestId = ID.parse().unwrap();
    let failure = DomainError::unavailable(ErrorCode::SourceExhausted);
    let mut mock = MockIdGenerator::new();
    mock.expect_next_account_id()
        .once()
        .return_const(Ok(account));
    mock.expect_next_user_session_id()
        .once()
        .return_const(Ok(session));
    mock.expect_next_user_challenge_id()
        .once()
        .return_const(Ok(challenge));
    mock.expect_next_deletion_request_id()
        .once()
        .return_const(Ok(deletion));
    mock.expect_next_account_id()
        .once()
        .return_const(Err(failure));
    mock.expect_next_user_session_id()
        .once()
        .return_const(Err(failure));
    mock.expect_next_user_challenge_id()
        .once()
        .return_const(Err(failure));
    mock.expect_next_deletion_request_id()
        .once()
        .return_const(Err(failure));
    let port: &dyn IdGenerator = &mock;
    assert_eq!(port.next_account_id().await, Ok(account));
    assert_eq!(port.next_user_session_id().await, Ok(session));
    assert_eq!(port.next_user_challenge_id().await, Ok(challenge));
    assert_eq!(port.next_deletion_request_id().await, Ok(deletion));
    assert_eq!(port.next_account_id().await, Err(failure));
    assert_eq!(port.next_user_session_id().await, Err(failure));
    assert_eq!(port.next_user_challenge_id().await, Err(failure));
    assert_eq!(port.next_deletion_request_id().await, Err(failure));
}

#[tokio::test]
async fn account_port_accepts_typed_subject_and_server_approval() {
    let account: AccountId = ID.parse().unwrap();
    let approval_id = ReviewedApprovalId::new([4; 32]);
    let mut mock = MockAccountRepository::new();
    mock.expect_lock_account()
        .withf(move |_, id| *id == account)
        .once()
        .returning(|_, _| Ok(None));
    mock.expect_lock_approval()
        .withf(move |_, id| *id == approval_id)
        .once()
        .returning(|_, _| Ok(None));
    mock.expect_consume_approval()
        .once()
        .returning(|_, _, _| Err(REFUSED));
    let port: &dyn AccountRepository = &mock;
    let mut transaction = tx();
    assert!(
        port.lock_account(&mut transaction, account)
            .await
            .unwrap()
            .is_none()
    );
    let result: Option<ReviewedApproval> = port
        .lock_approval(&mut transaction, approval_id)
        .await
        .unwrap();
    assert!(result.is_none());
    assert_eq!(
        port.consume_approval(&mut transaction, approval_id, OffsetDateTime::UNIX_EPOCH)
            .await,
        Err(REFUSED)
    );
}

#[tokio::test]
async fn otp_port_uses_scoped_proof_and_challenge_ids() {
    let challenge: UserChallengeId = ID.parse().unwrap();
    let proof = ChangeProofId::new([3; 32]);
    let mut mock = MockOtpRepository::new();
    mock.expect_lock_challenge()
        .withf(move |_, id| *id == challenge)
        .once()
        .returning(|_, _| Ok(None));
    mock.expect_lock_change_proof()
        .withf(move |_, id| *id == proof)
        .once()
        .returning(|_, _| Ok(None));
    mock.expect_consume_change_proof()
        .once()
        .returning(|_, _, _, _| Err(REFUSED));
    let port: &dyn OtpRepository = &mock;
    let mut transaction = tx();
    assert!(
        port.lock_challenge(&mut transaction, challenge)
            .await
            .unwrap()
            .is_none()
    );
    let result: Option<ChangeProof> = port
        .lock_change_proof(&mut transaction, proof)
        .await
        .unwrap();
    assert!(result.is_none());
    assert_eq!(
        port.consume_change_proof(
            &mut transaction,
            proof,
            &OtpBinding::SignIn,
            OffsetDateTime::UNIX_EPOCH
        )
        .await,
        Err(REFUSED)
    );
}

#[tokio::test]
async fn session_port_accepts_user_session_and_bearer_digest() {
    let session: UserSessionId = ID.parse().unwrap();
    let digest = SessionDigest::new([5; 32]);
    let mut mock = MockSessionRepository::new();
    mock.expect_find_session()
        .withf(move |_, candidate| *candidate == digest)
        .once()
        .returning(|_, _| Ok(None));
    mock.expect_revoke_session()
        .withf(move |_, candidate, _| *candidate == session)
        .once()
        .returning(|_, _, _| Err(REFUSED));
    let port: &dyn SessionRepository = &mock;
    let mut transaction = tx();
    assert!(
        port.find_session(&mut transaction, digest)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        port.revoke_session(&mut transaction, session, OffsetDateTime::UNIX_EPOCH)
            .await,
        Err(REFUSED)
    );
}

#[tokio::test]
async fn origin_port_accepts_binding_and_one_disposition() {
    let origin = OperationKey::new([1; 32]);
    let browser = BindingDigest::new([2; 32]);
    let mut mock = MockOriginRepository::new();
    mock.expect_take_origin()
        .withf(move |_, key, binding, disposition, _| {
            *key == origin && *binding == browser && *disposition == OriginDisposition::Cancel
        })
        .once()
        .returning(|_, _, _, _, _| Err(REFUSED));
    let port: &dyn OriginRepository = &mock;
    assert_eq!(
        port.take_origin(
            &mut tx(),
            origin,
            browser,
            OriginDisposition::Cancel,
            OffsetDateTime::UNIX_EPOCH
        )
        .await,
        Err(REFUSED)
    );
}

#[tokio::test]
async fn rate_limiter_charges_number_and_network_together() {
    let mut mock = MockRateLimiter::new();
    mock.expect_charge_pair()
        .once()
        .returning(|_, request: &RateCharge| {
            assert_ne!(request.phone.as_bytes(), request.network.as_bytes());
            Err(REFUSED)
        });
    let port: &dyn RateLimiter = &mock;
    let charge = RateCharge {
        subject: identity::ports::PhoneDigest::new([3; 32]),
        phone: PhoneRateKey::new([1; 32]),
        network: NetworkRateKey::new([2; 32]),
        purpose: RatePurpose::Verify,
        now: OffsetDateTime::UNIX_EPOCH,
        policy: RatePolicy {
            phone_limit: NonZeroU32::new(3).unwrap(),
            network_limit: NonZeroU32::new(5).unwrap(),
            window: Duration::MINUTE,
        },
    };
    assert_eq!(port.charge_pair(&mut tx(), &charge).await, Err(REFUSED));
}

#[tokio::test]
async fn crypto_port_accepts_challenge_bound_code_and_typed_failure() {
    let challenge: UserChallengeId = ID.parse().unwrap();
    let code = OtpCode::parse("012345").unwrap();
    let mut mock = MockIdentityCrypto::new();
    mock.expect_digest_otp()
        .withf(move |id, purpose, candidate| {
            *id == challenge && *purpose == OtpBinding::SignIn && candidate.expose() == b"012345"
        })
        .once()
        .returning(|_, _, _| Err(REFUSED));
    let port: &dyn IdentityCrypto = &mock;
    assert_eq!(
        port.digest_otp(challenge, &OtpBinding::SignIn, &code).await,
        Err(REFUSED)
    );
    assert!(!format!("{code:?}").contains("012345"));
}

#[tokio::test]
async fn user_sms_port_returns_classified_submission() {
    let request = UserOtpSms {
        challenge: ID.parse().unwrap(),
        recipient: PhoneNumber::from_canonical("+989120000001").unwrap(),
        code: OtpCode::parse("012345").unwrap(),
        expires_at: OffsetDateTime::UNIX_EPOCH + time::Duration::MINUTE,
    };
    let mut mock = MockSmsSender::new();
    let expected = request.clone();
    mock.expect_send_otp()
        .withf(move |candidate| candidate == &expected)
        .once()
        .returning(|_| SubmissionOutcome::Unknown);
    let port: &dyn SmsSender = &mock;
    assert_eq!(port.send_otp(request).await, SubmissionOutcome::Unknown);
}

#[tokio::test]
async fn identity_audit_port_accepts_typed_event_and_carries_failure() {
    let mut mock = MockIdentityAuditRepository::new();
    mock.expect_append()
        .once()
        .returning(|_, _, _| Err(REFUSED));
    let port: &dyn IdentityAuditRepository = &mock;
    let event = IdentityAuditEvent::IdentityErased {
        request: ID.parse().unwrap(),
        occurred_at: OffsetDateTime::UNIX_EPOCH,
    };
    assert_eq!(
        port.append(&mut tx(), OperationKey::new([6; 32]), &event)
            .await,
        Err(REFUSED)
    );
}
