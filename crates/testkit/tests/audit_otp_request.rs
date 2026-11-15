//! T414: primary challenge issuance has one complete, safe, atomic audit event.
use admin::{
    application::request_admin_otp::{RequestAdminOtp, RequestOtp},
    domain::{
        admin_state::{AdminState, Eligibility, SecurityEpoch},
        audit::{Actor, AuditAction, AuditMetadata, ReasonCode, Subject},
        auth_state::{AuthPurpose, BindingDigest},
        otp_state::OtpDigest,
        secrets::SecretBytes,
        security_policy::{RateLimitInput, SecurityPolicy, SecurityPolicyInput},
    },
    ports::{
        admin_authenticator::{IssuedOtp, MockAdminAuthenticator},
        admin_repository::{IdentityDigest, MockAdminRepository},
        audit_repository::MockAuditRepository,
        otp_challenge_repository::{MockOtpChallengeRepository, SubmissionCategory},
        rate_limit_repository::{MockRateLimitRepository, RateLimitStatus},
        sms_sender::MockSmsSender,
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
    rate_limit_repository::FakeRateLimitRepository, sms_sender::FakeSmsSender, store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};
use time::{Duration, OffsetDateTime};

fn policy() -> SecurityPolicy {
    SecurityPolicy::try_from(SecurityPolicyInput {
        otp_ttl_seconds: Some(60),
        primary_proof_ttl_seconds: Some(60),
        ceremony_ttl_seconds: Some(60),
        enrollment_ttl_seconds: Some(300),
        session_idle_ttl_seconds: Some(60),
        session_absolute_ttl_seconds: Some(300),
        otp_max_attempts: Some(3),
        subject_rate_limit: Some(RateLimitInput {
            max_attempts: Some(3),
            window_seconds: Some(300),
        }),
        origin_rate_limit: Some(RateLimitInput {
            max_attempts: Some(5),
            window_seconds: Some(300),
        }),
        rp_id: Some("tankhor.test".into()),
        origin: Some("https://tankhor.test".into()),
    })
    .unwrap()
}

fn request() -> RequestOtp {
    RequestOtp {
        phone: SecretBytes::new(b"09120000001".to_vec()),
        browser: BindingDigest::new([7; 32]),
        origin: BindingDigest::new([8; 32]),
        purpose: AuthPurpose::SignIn,
        predecessor: None,
    }
}

fn target() -> AdminId {
    "019a53a0-0000-7000-8000-000000000001".parse().unwrap()
}

#[tokio::test]
async fn audit_otp_request_has_complete_safe_fields_once() {
    mock_event().await;
    fake_event_and_rollback().await;
}

#[expect(
    clippy::too_many_lines,
    reason = "one exact successful cross-port audit interaction"
)]
async fn mock_event() {
    let now = OffsetDateTime::UNIX_EPOCH;
    let challenge: ChallengeId = "019a53a0-0000-7000-8000-000000000030".parse().unwrap();
    let audit_id = "019a53a0-0000-7000-8000-000000000040".parse().unwrap();
    let event_key = "019a53a0-0000-7000-8000-000000000041".parse().unwrap();
    let store = StoreId::new();
    let mut uow = MockUnitOfWork::new();
    uow.expect_begin().times(3).returning(move |mode| {
        assert_eq!(mode, TransactionMode::ReadWrite);
        Ok(TxHandle::new(store, mode, ()))
    });
    uow.expect_commit().times(3).returning(move |mut tx| {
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
    admins.expect_lock().times(1).returning(|_, ids| {
        assert_eq!(ids, vec![target()]);
        Ok(vec![AdminState::new(
            target(),
            Eligibility::Active,
            SecurityEpoch::new(0),
        )])
    });
    let mut otps = MockOtpChallengeRepository::new();
    otps.expect_issue()
        .times(1)
        .returning(|_, state, predecessor| {
            assert_eq!(state.binding().target, target());
            assert_eq!(predecessor, None);
            Ok(())
        });
    otps.expect_record_submission()
        .times(1)
        .returning(move |_, id, category| {
            assert_eq!(id, challenge);
            assert_eq!(category, SubmissionCategory::Accepted);
            Ok(())
        });
    let mut crypto = MockAdminAuthenticator::new();
    crypto
        .expect_identity_digest()
        .times(1)
        .returning(|_| Ok(IdentityDigest::new([1; 32])));
    crypto.expect_issue_otp().times(1).returning(move |id| {
        assert_eq!(id, challenge);
        Ok(IssuedOtp {
            code: SecretBytes::new(b"123456".to_vec()),
            digest: OtpDigest::new([9; 32]),
        })
    });
    let mut clock = MockClock::new();
    clock.expect_now().returning(move || Ok(now));
    let mut ids = MockIdGenerator::new();
    ids.expect_next_challenge_id()
        .times(1)
        .returning(move || Ok(challenge));
    ids.expect_next_audit_id().times(2).returning({
        let mut values = vec![audit_id, event_key].into_iter();
        move || Ok(values.next().unwrap())
    });
    let mut audits = MockAuditRepository::new();
    audits.expect_append().times(1).returning(move |_, entry| {
        assert_eq!(entry.id(), audit_id);
        assert_eq!(entry.event_key(), event_key);
        assert_eq!(entry.actor(), Actor::Admin(target()));
        assert_eq!(entry.action(), AuditAction::OtpRequested);
        assert_eq!(entry.subject(), Subject::Admin(target()));
        assert_eq!(entry.occurred_at(), now);
        assert_eq!(entry.reason(), ReasonCode::Authentication);
        assert_eq!(entry.metadata(), &AuditMetadata::None);
        Ok(())
    });
    let mut primary = MockSmsSender::new();
    primary
        .expect_send_otp()
        .times(1)
        .returning(|_| SubmissionCategory::Accepted);
    let secondary = MockSmsSender::new();
    RequestAdminOtp {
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
        policy: &policy(),
    }
    .execute(request())
    .await
    .unwrap();
}

async fn fake_event_and_rollback() {
    for fail_audit in [false, true] {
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
        let crypto = FakeAdminAuthenticator::controlled_fixture();
        let clock = FixedClock::new(OffsetDateTime::UNIX_EPOCH);
        let ids = SequenceIdGenerator::new(100);
        let primary = FakeSmsSender::new(vec![SubmissionCategory::Accepted]);
        let secondary = FakeSmsSender::new(vec![]);
        if fail_audit {
            audits.fail_next_append();
        }
        let result = RequestAdminOtp {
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
            policy: &policy(),
        }
        .execute(request())
        .await;
        assert_eq!(result.is_ok(), !fail_audit);
        let state = store.try_read_committed().unwrap();
        if fail_audit {
            assert!(state.admin_otps.is_empty());
            assert!(state.audit_entries.is_empty());
            assert!(primary.captured().is_empty());
        } else {
            assert_eq!(state.admin_otps.len(), 1);
            assert_eq!(state.audit_entries.len(), 1);
            let entry = state.audit_entries.values().next().unwrap();
            assert_eq!(entry.actor(), Actor::Admin(target()));
            assert_eq!(entry.action(), AuditAction::OtpRequested);
            assert_eq!(entry.subject(), Subject::Admin(target()));
            assert_eq!(entry.occurred_at(), OffsetDateTime::UNIX_EPOCH);
            assert_eq!(entry.reason(), ReasonCode::Authentication);
            assert_eq!(entry.metadata(), &AuditMetadata::None);
            let safe = format!("{entry:?}");
            for canary in ["123456", "09120000001", "+989120000001", "OtpDigest"] {
                assert!(!safe.contains(canary));
            }
        }
    }
}
