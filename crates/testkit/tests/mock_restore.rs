use std::net::{IpAddr, Ipv4Addr};

use identity::{
    application::verify_otp::{VerifyInput, VerifyOtp, VerifyResult},
    domain::{
        analytics::{RESTORED, derive_event_key},
        origin::{AccountSection, Intent, Origin, PriorSelection},
    },
    ports::{
        AccountRecord, AccountState, AnalyticsEvent, Bearer, BindingDigest, ChallengeRecord,
        ChallengeState, EncryptedPhone, FrozenDeletion, MockAccountRepository,
        MockAnalyticsRepository, MockIdentityCrypto, MockOriginRepository, MockOtpRepository,
        MockRateLimiter, MockSessionRepository, NetworkRateKey, OperationKey, OriginCategory,
        OriginClaims, OriginDisposition, OriginRecord, OriginTake, OtpBinding, OtpDigest,
        PhoneDigest, PhoneRateKey, PhoneRecord, Preferences, RateDecision, RatePolicy,
        SessionDigest, SignedOrigin, Tokens,
    },
};
use kernel::{
    ids::{AccountId, DeletionRequestId, UserChallengeId, UserSessionId},
    locale::{Locale, Theme},
    ports::{
        clock::MockClock,
        id_generator::MockIdGenerator,
        unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
    },
};
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const PHONE: PhoneDigest = PhoneDigest::new([1; 32]);
const BROWSER: BindingDigest = BindingDigest::new([2; 32]);
const ORIGIN: OperationKey = OperationKey::new([3; 32]);
const ATTEMPT: OperationKey = OperationKey::new([4; 32]);

#[expect(
    clippy::too_many_lines,
    reason = "direct ordering across the borrowed verification UoW"
)]
async fn restore(at_deadline: bool) -> VerifyResult {
    let account: AccountId = "019a53a0-0000-7000-8000-000000000031".parse().unwrap();
    let request: DeletionRequestId = "019a53a0-0000-7000-8000-000000000032".parse().unwrap();
    let challenge: UserChallengeId = "019a53a0-0000-7000-8000-000000000033".parse().unwrap();
    let session: UserSessionId = "019a53a0-0000-7000-8000-000000000034".parse().unwrap();
    let pending = AccountRecord {
        id: account,
        phone: PhoneRecord {
            digest: PHONE,
            encrypted: EncryptedPhone::from_envelope(vec![1]),
        },
        state: AccountState::PendingDeletion(request),
        generation: 4,
        phone_version: 2,
        version: 7,
        preferences: Preferences {
            locale: Locale::En,
            theme: Theme::Dark,
        },
    };
    let mut restored = pending.clone();
    restored.state = AccountState::Active;
    restored.version += 1;
    let terms = FrozenDeletion {
        id: request,
        account,
        operation: OperationKey::new([5; 32]),
        accepted_at: NOW - Duration::days(29),
        deadline: if at_deadline {
            NOW
        } else {
            NOW + Duration::days(1)
        },
        setting: "019a53a0-0000-7000-8000-000000000035".parse().unwrap(),
        disclosed: Tokens(120),
    };
    let mut sequence = mockall::Sequence::new();
    let mut analytics = MockAnalyticsRepository::new();
    let mut uow = MockUnitOfWork::new();
    let mut accounts = MockAccountRepository::new();
    let mut otps = MockOtpRepository::new();
    let mut sessions = MockSessionRepository::new();
    let mut origins = MockOriginRepository::new();
    let mut rates = MockRateLimiter::new();
    let mut clock = MockClock::new();
    let mut ids = MockIdGenerator::new();
    let mut crypto = MockIdentityCrypto::new();
    let store = StoreId::new();

    crypto.expect_lookup_digest().once().return_const(Ok(PHONE));
    crypto
        .expect_phone_rate_key()
        .once()
        .return_const(Ok(PhoneRateKey::new([6; 32])));
    crypto
        .expect_network_rate_key()
        .once()
        .return_const(Ok(NetworkRateKey::new([7; 32])));
    uow.expect_begin()
        .withf(|mode| *mode == TransactionMode::ReadWrite)
        .once()
        .in_sequence(&mut sequence)
        .returning(move |mode| Ok(TxHandle::new(store, mode, ())));
    otps.expect_lock_challenge()
        .withf(move |_, id| *id == challenge)
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(Some(ChallengeRecord {
            id: challenge,
            phone: PHONE,
            browser: BROWSER,
            binding: OtpBinding::PendingRestore(request),
            digest: OtpDigest::new([8; 32]),
            expires_at: NOW + Duration::minutes(2),
            resend_at: NOW,
            attempts_left: 3,
            state: ChallengeState::Pending,
            operation: OperationKey::new([9; 32]),
        })));
    accounts
        .expect_lock_phone()
        .withf(|_, digest| *digest == PHONE)
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(Some(pending)));
    accounts
        .expect_lock_pending_deletion()
        .withf(move |_, id| *id == request)
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(Some(terms)));
    clock
        .expect_now()
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(NOW));
    rates
        .expect_charge_pair()
        .withf(|_, charge| charge.now == NOW)
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(RateDecision::Allowed));
    if !at_deadline {
        crypto
            .expect_verify_origin()
            .once()
            .return_const(Ok(OriginClaims {
                origin: ORIGIN,
                browser: BROWSER,
                expires_at: NOW + Duration::minutes(3),
            }));
        crypto
            .expect_verify_otp()
            .withf(move |id, binding, code, digest| {
                *id == challenge
                    && *binding == OtpBinding::PendingRestore(request)
                    && code.expose() == b"012345"
                    && *digest == OtpDigest::new([8; 32])
            })
            .once()
            .in_sequence(&mut sequence)
            .return_const(Ok(true));
        otps.expect_consume_challenge()
            .withf(move |_, id, browser, binding, now| {
                *id == challenge
                    && *browser == BROWSER
                    && *binding == OtpBinding::PendingRestore(request)
                    && *now == NOW
            })
            .once()
            .in_sequence(&mut sequence)
            .return_const(Ok(()));
        accounts
            .expect_restore_account()
            .withf(move |_, id, now| *id == request && *now == NOW)
            .once()
            .in_sequence(&mut sequence)
            .return_const(Ok(restored));
        // The committed restore is a §13 fact keyed beside its verification operation.
        analytics
            .expect_record()
            .once()
            .in_sequence(&mut sequence)
            .withf(move |_, key, at, event| {
                *key == derive_event_key(&ATTEMPT, RESTORED)
                    && *at == NOW
                    && *event == AnalyticsEvent::AccountRestored { account }
            })
            .returning(|_, _, _, _| Ok(()));
        ids.expect_next_user_session_id()
            .once()
            .in_sequence(&mut sequence)
            .return_const(Ok(session));
        crypto
            .expect_issue_bearer()
            .once()
            .return_const(Ok(Bearer::from_bytes([10; 32])));
        crypto
            .expect_digest_bearer()
            .once()
            .return_const(Ok(SessionDigest::new([11; 32])));
        sessions
            .expect_insert_session()
            .withf(move |_, record| {
                record.account == account
                    && record.id == session
                    && record.generation == 4
                    && record.issued_at == NOW
                    && record.revoked_at.is_none()
            })
            .once()
            .in_sequence(&mut sequence)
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
            .in_sequence(&mut sequence)
            .returning(|_, _, _, _, _| {
                Ok(OriginTake {
                    disposition: OriginDisposition::Resume,
                    action_key: ORIGIN,
                    record: OriginRecord {
                        key: ORIGIN,
                        browser: BROWSER,
                        expires_at: NOW + Duration::minutes(3),
                        selection: Origin::new(
                            PriorSelection::SafeExit,
                            Intent::Account(AccountSection::Account),
                        )
                        .encode()
                        .unwrap(),
                    },
                })
            });
        // The same transaction also carries the returning completion, keyed on the
        // verification operation between the origin take and the resume authority.
        analytics
            .expect_record()
            .once()
            .in_sequence(&mut sequence)
            .withf(move |_, key, at, event| {
                *key == ATTEMPT
                    && *at == NOW
                    && *event
                        == AnalyticsEvent::AuthCompleted {
                            account,
                            origin: OriginCategory::AccountAccess,
                            new_account: false,
                        }
            })
            .returning(|_, _, _, _| Ok(()));
        origins
            .expect_record_resume()
            .withf(move |_, key, browser, authority| {
                *key == ORIGIN
                    && *browser == BROWSER
                    && authority.account == account
                    && authority.challenge == challenge
                    && authority.operation == ATTEMPT
            })
            .once()
            .in_sequence(&mut sequence)
            .return_const(Ok(()));
    }
    uow.expect_commit()
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(()));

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
        phone: "09120001234",
        code: "012345",
        browser: BROWSER,
        network: IpAddr::V4(Ipv4Addr::LOCALHOST),
        challenge,
        operation: ATTEMPT,
        origin: &SignedOrigin::from_envelope(vec![12]),
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn mock_restore_rechecks_request_before_issuing_session() {
    assert!(matches!(
        restore(false).await,
        VerifyResult::Authenticated {
            action_key: ORIGIN,
            ..
        }
    ));
}

#[tokio::test]
async fn mock_restore_at_frozen_deadline_never_consumes_proof_or_issues_session() {
    assert!(matches!(restore(true).await, VerifyResult::InvalidProof));
}
