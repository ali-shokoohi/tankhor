use std::net::{IpAddr, Ipv4Addr};

use identity::{
    application::verify_otp::{VerifyInput, VerifyOtp, VerifyResult},
    domain::origin::{AccountSection, Intent, Origin, PriorSelection},
    ports::{
        AccountState, AnalyticsEvent, Bearer, BindingDigest, ChallengeRecord, ChallengeState,
        EncryptedPhone, MockAccountRepository, MockAnalyticsRepository, MockIdentityCrypto,
        MockOriginRepository, MockOtpRepository, MockRateLimiter, MockSessionRepository,
        NetworkRateKey, OperationKey, OriginCategory, OriginClaims, OriginDisposition,
        OriginRecord, OriginTake, OtpBinding, OtpDigest, PhoneDigest, PhoneRateKey, RateDecision,
        RatePolicy, RatePurpose, SessionDigest, SignedOrigin,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::{AccountId, UserChallengeId, UserSessionId},
    ports::{
        clock::MockClock,
        id_generator::MockIdGenerator,
        unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
    },
};
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const BROWSER: BindingDigest = BindingDigest::new([1; 32]);
const PHONE: PhoneDigest = PhoneDigest::new([2; 32]);
const PHONE_RATE: PhoneRateKey = PhoneRateKey::new([3; 32]);
const NETWORK_RATE: NetworkRateKey = NetworkRateKey::new([4; 32]);
const ATTEMPT: OperationKey = OperationKey::new([5; 32]);
const ORIGIN: OperationKey = OperationKey::new([6; 32]);
const ACTION: OperationKey = OperationKey::new([7; 32]);
const DIGEST: OtpDigest = OtpDigest::new([8; 32]);
const SESSION: SessionDigest = SessionDigest::new([9; 32]);
const PHONE_INPUT: &str = "09120001234";
const CODE: &str = "012345";

#[derive(Clone, Copy)]
enum Case {
    Success,
    Wrong,
    Unbound,
    UnknownCommit,
}

#[expect(
    clippy::too_many_lines,
    reason = "one ordered transaction across six ports"
)]
async fn scenario(case: Case) -> Result<VerifyResult, DomainError> {
    let challenge: UserChallengeId = "019a53a0-0000-7000-8000-000000000011".parse().unwrap();
    let account: AccountId = "019a53a0-0000-7000-8000-000000000012".parse().unwrap();
    let session: UserSessionId = "019a53a0-0000-7000-8000-000000000013".parse().unwrap();
    let browser = if matches!(case, Case::Unbound) {
        BindingDigest::new([10; 32])
    } else {
        BROWSER
    };
    let mut seq = mockall::Sequence::new();
    let mut uow = MockUnitOfWork::new();
    let mut accounts = MockAccountRepository::new();
    let mut otps = MockOtpRepository::new();
    let mut sessions = MockSessionRepository::new();
    let mut origins = MockOriginRepository::new();
    let mut rates = MockRateLimiter::new();
    let mut clock = MockClock::new();
    let mut ids = MockIdGenerator::new();
    let mut crypto = MockIdentityCrypto::new();

    crypto.expect_lookup_digest().once().returning(|phone| {
        assert_eq!(phone.expose(), "+989120001234");
        Ok(PHONE)
    });
    crypto
        .expect_phone_rate_key()
        .once()
        .return_const(Ok(PHONE_RATE));
    crypto
        .expect_network_rate_key()
        .withf(|ip| *ip == IpAddr::V4(Ipv4Addr::LOCALHOST))
        .once()
        .return_const(Ok(NETWORK_RATE));
    uow.expect_begin()
        .withf(|mode| *mode == TransactionMode::ReadWrite)
        .once()
        .in_sequence(&mut seq)
        .returning(|mode| Ok(TxHandle::new(StoreId::new(), mode, ())));
    otps.expect_lock_challenge()
        .withf(move |_, id| *id == challenge)
        .once()
        .in_sequence(&mut seq)
        .returning(move |_, _| {
            Ok(Some(ChallengeRecord {
                id: challenge,
                phone: PHONE,
                browser,
                binding: OtpBinding::SignIn,
                digest: DIGEST,
                expires_at: NOW + Duration::minutes(2),
                resend_at: NOW,
                attempts_left: 3,
                state: ChallengeState::Pending,
                operation: OperationKey::new([11; 32]),
            }))
        });
    clock
        .expect_now()
        .once()
        .in_sequence(&mut seq)
        .return_const(Ok(NOW));
    rates
        .expect_charge_pair()
        .withf(|_, charge| {
            charge.phone == PHONE_RATE
                && charge.network == NETWORK_RATE
                && charge.now == NOW
                && charge.purpose == RatePurpose::Verify
        })
        .once()
        .in_sequence(&mut seq)
        .return_const(Ok(RateDecision::Allowed));

    let consumes = matches!(case, Case::Success | Case::UnknownCommit);
    let mut analytics = MockAnalyticsRepository::new();
    if !matches!(case, Case::Unbound) {
        let reference = SignedOrigin::from_envelope(vec![19]);
        crypto
            .expect_verify_origin()
            .withf(move |actual| actual == &reference)
            .once()
            .return_const(Ok(OriginClaims {
                origin: ORIGIN,
                browser: BROWSER,
                expires_at: NOW + Duration::minutes(2),
            }));
        crypto
            .expect_verify_otp()
            .withf(move |id, purpose, code, digest| {
                *id == challenge
                    && *purpose == OtpBinding::SignIn
                    && code.expose() == CODE.as_bytes()
                    && *digest == DIGEST
            })
            .once()
            .in_sequence(&mut seq)
            .return_const(Ok(consumes));
    }
    if matches!(case, Case::Wrong) {
        otps.expect_record_guess()
            .withf(move |_, id, operation, now| {
                *id == challenge && *operation == ATTEMPT && *now == NOW
            })
            .once()
            .in_sequence(&mut seq)
            .return_const(Ok(()));
    }
    if consumes {
        accounts
            .expect_lock_phone()
            .withf(|_, phone| *phone == PHONE)
            .once()
            .in_sequence(&mut seq)
            .return_const(Ok(None));
        otps.expect_consume_challenge()
            .withf(move |_, id, browser, purpose, now| {
                *id == challenge
                    && *browser == BROWSER
                    && *purpose == OtpBinding::SignIn
                    && *now == NOW
            })
            .once()
            .in_sequence(&mut seq)
            .return_const(Ok(()));
        ids.expect_next_account_id()
            .once()
            .in_sequence(&mut seq)
            .return_const(Ok(account));
        crypto
            .expect_protect_phone()
            .withf(move |id, phone| *id == account && phone.expose() == "+989120001234")
            .once()
            .return_const(Ok(EncryptedPhone::from_envelope(vec![22])));
        accounts
            .expect_resolve_verified_phone()
            .withf(move |_, candidate| {
                candidate.id == account
                    && candidate.phone.digest == PHONE
                    && candidate.state == AccountState::Active
            })
            .once()
            .in_sequence(&mut seq)
            .returning(|_, candidate| Ok(candidate.clone()));
        ids.expect_next_user_session_id()
            .once()
            .in_sequence(&mut seq)
            .return_const(Ok(session));
        crypto
            .expect_issue_bearer()
            .once()
            .return_const(Ok(Bearer::from_bytes([23; 32])));
        crypto
            .expect_digest_bearer()
            .withf(|bearer| *bearer.expose() == [23; 32])
            .once()
            .return_const(Ok(SESSION));
        sessions
            .expect_insert_session()
            .withf(move |_, value| {
                value.account == account
                    && value.id == session
                    && value.digest == SESSION
                    && value.issued_at == NOW
                    && value.expires_at == NOW + Duration::days(2)
                    && value.revoked_at.is_none()
            })
            .once()
            .in_sequence(&mut seq)
            .return_const(Ok(()));
        origins
            .expect_take_origin()
            .withf(|_, key, browser, disposition, now| {
                *key == ORIGIN
                    && *browser == BROWSER
                    && *disposition == OriginDisposition::Resume
                    && *now == NOW
            })
            .once()
            .in_sequence(&mut seq)
            .returning(|_, _, _, _, _| {
                Ok(OriginTake {
                    disposition: OriginDisposition::Resume,
                    action_key: ACTION,
                    record: OriginRecord {
                        key: ORIGIN,
                        browser: BROWSER,
                        expires_at: NOW + Duration::minutes(2),
                        selection: Origin::new(
                            PriorSelection::SafeExit,
                            Intent::Account(AccountSection::Account),
                        )
                        .encode()
                        .unwrap(),
                    },
                })
            });
        // The committed sign-in is relayed as §13 telemetry inside the same transaction,
        // keyed on the verification operation, between the origin take and resume record.
        analytics
            .expect_record()
            .once()
            .in_sequence(&mut seq)
            .withf(move |_, key, at, event| {
                *key == ATTEMPT
                    && *at == NOW
                    && *event
                        == AnalyticsEvent::AuthCompleted {
                            account,
                            origin: OriginCategory::AccountAccess,
                            new_account: true,
                        }
            })
            .returning(|_, _, _, _| Ok(()));
        origins
            .expect_record_resume()
            .withf(move |_, origin, browser, authority| {
                *origin == ORIGIN
                    && *browser == BROWSER
                    && authority.account == account
                    && authority.challenge == challenge
                    && authority.operation == ATTEMPT
            })
            .once()
            .in_sequence(&mut seq)
            .return_const(Ok(()));
    }
    uow.expect_commit()
        .once()
        .in_sequence(&mut seq)
        .returning(move |_| {
            if matches!(case, Case::UnknownCommit) {
                Err(DomainError::unknown_commit(ErrorCode::CommitOutcomeUnknown))
            } else {
                Ok(())
            }
        });

    VerifyOtp {
        uow: &uow,
        accounts: &accounts,
        otps: &otps,
        sessions: &sessions,
        origins: &origins,
        rates: &rates,
        clock: &clock,
        ids: &ids,
        crypto: &crypto,
        analytics: &analytics,
        rate: RatePolicy {
            phone_limit: 4.try_into().unwrap(),
            network_limit: 9.try_into().unwrap(),
            window: Duration::minutes(4),
        },
        session_lifetime: Duration::days(2),
    }
    .execute(VerifyInput {
        phone: PHONE_INPUT,
        code: CODE,
        browser: BROWSER,
        network: IpAddr::V4(Ipv4Addr::LOCALHOST),
        challenge,
        operation: ATTEMPT,
        origin: &SignedOrigin::from_envelope(vec![19]),
    })
    .await
}

#[tokio::test]
async fn verify_consumes_bound_proof_once() {
    let VerifyResult::Authenticated {
        bearer, action_key, ..
    } = scenario(Case::Success).await.unwrap()
    else {
        panic!("expected a session after known commit");
    };
    let expected_bearer = Bearer::from_bytes([23; 32]);
    assert_eq!(bearer, expected_bearer);
    assert_eq!(action_key, ACTION);
}

#[tokio::test]
async fn wrong_guess_commits_attempt_and_never_writes_account() {
    assert!(matches!(
        scenario(Case::Wrong).await.unwrap(),
        VerifyResult::WrongCode
    ));
    assert!(matches!(
        scenario(Case::Unbound).await.unwrap(),
        VerifyResult::InvalidProof
    ));
}

#[tokio::test]
async fn unknown_commit_never_returns_a_bearer() {
    assert!(
        scenario(Case::UnknownCommit)
            .await
            .unwrap_err()
            .is_unknown_commit()
    );
}
