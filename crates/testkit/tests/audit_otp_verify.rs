//! T416: restricted primary proof verification has one safe, atomic audit event.
use admin::{
    application::{
        request_admin_otp::{RequestAdminOtp, RequestOtp},
        verify_admin_otp::{VerifyAdminOtp, VerifyOtp},
    },
    domain::{
        admin_state::{AdminState, Eligibility, SecurityEpoch},
        audit::{Actor, AuditAction, AuditMetadata, ReasonCode, Subject},
        auth_state::{AuthPurpose, BindingDigest},
        otp_state::{OtpBinding, OtpDigest, OtpInput, OtpState},
        secrets::SecretBytes,
    },
    ports::{
        admin_authenticator::{MockAdminAuthenticator, TokenPurpose},
        admin_repository::{IdentityDigest, MockAdminRepository},
        audit_repository::MockAuditRepository,
        otp_challenge_repository::{MockOtpChallengeRepository, SubmissionCategory},
        rate_limit_repository::{MockRateLimitRepository, RateLimitStatus},
        session_store::MockSessionStore,
    },
};
use kernel::{
    ids::{AdminId, ChallengeId},
    ports::{
        clock::MockClock,
        id_generator::MockIdGenerator,
        unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
    },
};
use testkit::fakes::{
    admin_authenticator::FakeAdminAuthenticator, admin_repository::FakeAdminRepository,
    audit_repository::FakeAuditRepository, clock::FixedClock, id_generator::SequenceIdGenerator,
    otp_challenge_repository::FakeOtpChallengeRepository,
    rate_limit_repository::FakeRateLimitRepository, session_store::FakeSessionStore,
    sms_sender::FakeSmsSender, store::FakeStore, unit_of_work::FakeUnitOfWork,
};
use time::{Duration, OffsetDateTime};
#[path = "support/otp_policy.rs"]
mod otp_policy;

fn target() -> AdminId {
    "019a53a0-0000-7000-8000-000000000001".parse().unwrap()
}

fn challenge() -> ChallengeId {
    "019a53a0-0000-7000-8000-000000000030".parse().unwrap()
}

fn request() -> VerifyOtp {
    VerifyOtp {
        phone: SecretBytes::new(b"09120000001".to_vec()),
        challenge: challenge(),
        code: SecretBytes::new(b"123456".to_vec()),
        browser: BindingDigest::new([7; 32]),
        origin: BindingDigest::new([8; 32]),
        purpose: AuthPurpose::SignIn,
    }
}

#[tokio::test]
async fn audit_otp_verify_has_complete_safe_fields_once() {
    mock_event().await;
    fake_event_and_rollback().await;
}

#[expect(
    clippy::too_many_lines,
    reason = "one exact successful cross-port audit interaction"
)]
async fn mock_event() {
    let now = OffsetDateTime::UNIX_EPOCH;
    let store = StoreId::new();
    let state = OtpState::try_from(OtpInput {
        id: challenge(),
        binding: OtpBinding {
            target: target(),
            browser: BindingDigest::new([7; 32]),
            purpose: AuthPurpose::SignIn,
            epoch: SecurityEpoch::new(0),
        },
        digest: OtpDigest::new([9; 32]),
        issued_at: now,
        expires_at: now + Duration::MINUTE,
        max_attempts: 3,
        failed_attempts: 0,
    })
    .unwrap();
    let audit_id = "019a53a0-0000-7000-8000-000000000040".parse().unwrap();
    let event_key = "019a53a0-0000-7000-8000-000000000041".parse().unwrap();
    let mut uow = MockUnitOfWork::new();
    uow.expect_begin().times(2).returning(move |mode| {
        assert_eq!(mode, TransactionMode::ReadWrite);
        Ok(TxHandle::new(store, mode, ()))
    });
    uow.expect_commit().times(2).returning(move |mut tx| {
        tx.take::<()>(store)?;
        Ok(())
    });
    uow.expect_rollback().times(0);
    let mut rates = MockRateLimitRepository::new();
    rates
        .expect_increment()
        .times(2)
        .returning(move |_, _, _, _| {
            Ok(RateLimitStatus {
                count: 1,
                started_at: now,
                expires_at: now + Duration::minutes(5),
                blocked_until: None,
                allowed: true,
            })
        });
    let mut admins = MockAdminRepository::new();
    admins.expect_find_by_identity().times(1).returning(|_, _| {
        Ok(Some(AdminState::new(
            target(),
            Eligibility::Active,
            SecurityEpoch::new(0),
        )))
    });
    admins.expect_lock().times(1).returning(|_, _| {
        Ok(vec![AdminState::new(
            target(),
            Eligibility::Active,
            SecurityEpoch::new(0),
        )])
    });
    let mut otps = MockOtpChallengeRepository::new();
    otps.expect_lock()
        .times(2)
        .returning(move |_, _| Ok(Some(state.clone())));
    otps.expect_consume_once()
        .times(1)
        .returning(|_, _, _| Ok(()));
    let mut sessions = MockSessionStore::new();
    sessions
        .expect_create_pending()
        .times(1)
        .returning(|_, _| Ok(()));
    let mut crypto = MockAdminAuthenticator::new();
    crypto
        .expect_identity_digest()
        .times(1)
        .returning(|_| Ok(IdentityDigest::new([1; 32])));
    crypto
        .expect_verify_otp()
        .times(1)
        .returning(|_, _, _| Ok(true));
    crypto.expect_issue_token().times(1).returning(|purpose| {
        assert_eq!(purpose, TokenPurpose::PrimaryProof);
        Ok(SecretBytes::new(b"synthetic-proof-token".to_vec()))
    });
    crypto
        .expect_token_digest()
        .times(1)
        .returning(|_, _| Ok(BindingDigest::new([3; 32])));
    let mut clock = MockClock::new();
    clock.expect_now().returning(move || Ok(now));
    let mut ids = MockIdGenerator::new();
    ids.expect_next_session_id()
        .times(1)
        .returning(|| Ok("019a53a0-0000-7000-8000-000000000032".parse().unwrap()));
    ids.expect_next_challenge_id()
        .times(1)
        .returning(|| Ok("019a53a0-0000-7000-8000-000000000031".parse().unwrap()));
    ids.expect_next_audit_id().times(2).returning({
        let mut values = vec![audit_id, event_key].into_iter();
        move || Ok(values.next().unwrap())
    });
    let mut audits = MockAuditRepository::new();
    audits.expect_append().times(1).returning(move |_, entry| {
        assert_eq!(entry.id(), audit_id);
        assert_eq!(entry.event_key(), event_key);
        assert_eq!(entry.actor(), Actor::Admin(target()));
        assert_eq!(entry.action(), AuditAction::PrimaryVerified);
        assert_eq!(entry.subject(), Subject::Admin(target()));
        assert_eq!(entry.occurred_at(), now);
        assert_eq!(entry.reason(), ReasonCode::Authentication);
        assert_eq!(entry.metadata(), &AuditMetadata::None);
        Ok(())
    });
    VerifyAdminOtp {
        uow: &uow,
        admins: &admins,
        rates: &rates,
        otps: &otps,
        sessions: &sessions,
        audits: &audits,
        authenticator: &crypto,
        clock: &clock,
        ids: &ids,
        policy: &otp_policy::policy(),
    }
    .execute(request())
    .await
    .unwrap();
}

async fn fake_event_and_rollback() {
    for fail_audit in [false, true] {
        let now = OffsetDateTime::UNIX_EPOCH;
        let store = FakeStore::new();
        store.seed(|state| {
            state.admins.insert(
                target(),
                AdminState::new(target(), Eligibility::Active, SecurityEpoch::new(0)),
            );
            state.admin_identities.insert([1; 32], target());
        });
        let uow = FakeUnitOfWork::new(store.clone());
        let admins = FakeAdminRepository::new(store.clone());
        let rates = FakeRateLimitRepository::new(store.clone());
        let otps = FakeOtpChallengeRepository::new(store.clone());
        let audits = FakeAuditRepository::new(store.clone());
        let sessions = FakeSessionStore::new(store.clone());
        let crypto = FakeAdminAuthenticator::controlled_fixture();
        let clock = FixedClock::new(now);
        let ids = SequenceIdGenerator::new(100);
        let primary = FakeSmsSender::new(vec![SubmissionCategory::Accepted]);
        let secondary = FakeSmsSender::new(vec![]);
        let policy = otp_policy::policy();
        let delivery = RequestAdminOtp {
            uow: &uow,
            admins: &admins,
            rates: &rates,
            otps: &otps,
            audits: &audits,
            authenticator: &crypto,
            clock: &clock,
            ids: &ids,
            primary: &primary,
            secondary: &secondary,
            policy: &policy,
        };
        delivery
            .execute(RequestOtp {
                phone: SecretBytes::new(b"09120000001".to_vec()),
                browser: BindingDigest::new([7; 32]),
                origin: BindingDigest::new([8; 32]),
                purpose: AuthPurpose::SignIn,
                predecessor: None,
            })
            .await
            .unwrap();
        assert!(primary.captured().is_empty());
        assert!(delivery.process_one().await.unwrap());
        let sms = primary.captured()[0].clone();
        let before = store.try_read_committed().unwrap().admin_otps[&sms.challenge].clone();
        if fail_audit {
            audits.fail_next_append();
        }
        let result = VerifyAdminOtp {
            uow: &uow,
            admins: &admins,
            rates: &rates,
            otps: &otps,
            sessions: &sessions,
            audits: &audits,
            authenticator: &crypto,
            clock: &clock,
            ids: &ids,
            policy: &policy,
        }
        .execute(VerifyOtp {
            challenge: sms.challenge,
            code: sms.code.clone(),
            ..request()
        })
        .await;
        assert_eq!(result.is_ok(), !fail_audit);
        let state = store.try_read_committed().unwrap();
        let events: Vec<_> = state
            .audit_entries
            .values()
            .filter(|entry| entry.action() == AuditAction::PrimaryVerified)
            .collect();
        assert_eq!(events.len(), usize::from(!fail_audit));
        if fail_audit {
            assert!(state.admin_pending.is_empty());
            assert_eq!(state.admin_otps[&sms.challenge], before);
        } else {
            let entry = events[0];
            assert_eq!(entry.actor(), Actor::Admin(target()));
            assert_eq!(entry.subject(), Subject::Admin(target()));
            assert_eq!(entry.occurred_at(), now);
            assert_eq!(entry.reason(), ReasonCode::Authentication);
            assert_eq!(entry.metadata(), &AuditMetadata::None);
            let safe = format!("{entry:?}");
            for canary in ["987001", "09120000001", "+989120000001", "synthetic-token"] {
                assert!(!safe.contains(canary));
            }
        }
    }
}
