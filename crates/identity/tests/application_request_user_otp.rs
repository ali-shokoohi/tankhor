use std::net::{IpAddr, Ipv4Addr};

use identity::{
    application::request_otp::{RequestOtp, SendRequest, SendResult, SendStep},
    domain::{
        analytics::{DISPATCH_PRIMARY, DISPATCH_SECONDARY, derive_event_key},
        otp::OtpPolicy,
    },
    ports::{
        AnalyticsEvent, AuthFailure, BindingDigest, ChallengeState, MockAccountRepository,
        MockAnalyticsRepository, MockIdentityCrypto, MockOtpRepository, MockRateLimiter,
        MockSmsSender, NetworkRateKey, OperationKey, OtpBinding, OtpCode, OtpDigest, PhoneDigest,
        PhoneRateKey, ProviderSlot, RateDecision, RatePolicy, RatePurpose, SendInspection,
        SubmissionOutcome,
    },
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::UserChallengeId,
    ports::{
        clock::MockClock,
        id_generator::MockIdGenerator,
        unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
    },
};
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const BROWSER: BindingDigest = BindingDigest::new([4; 32]);
const OPERATION: OperationKey = OperationKey::new([5; 32]);
const PHONE: PhoneDigest = PhoneDigest::new([6; 32]);
const PHONE_RATE: PhoneRateKey = PhoneRateKey::new([7; 32]);
const NETWORK_RATE: NetworkRateKey = NetworkRateKey::new([8; 32]);
const NETWORK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

#[derive(Clone, Copy)]
enum Commit {
    Known,
    Uncertain,
}

fn policy() -> OtpPolicy {
    let budgets = RatePolicy {
        phone_limit: 3.try_into().unwrap(),
        network_limit: 7.try_into().unwrap(),
        window: Duration::minutes(5),
    };
    OtpPolicy::new(
        Duration::MINUTE,
        Duration::seconds(20),
        4.try_into().unwrap(),
        budgets,
        budgets,
    )
    .unwrap()
}

#[expect(
    clippy::too_many_lines,
    reason = "ordered cross-port expectations for the complete send"
)]
async fn drive(
    first: SubmissionOutcome,
    second: Option<SubmissionOutcome>,
    after_primary: OffsetDateTime,
    commit: Commit,
) -> Result<SendResult, DomainError> {
    let mut order = mockall::Sequence::new();
    let store = StoreId::new();
    let challenge: UserChallengeId = "019a53a0-0000-7000-8000-000000000030".parse().unwrap();
    let mut uow = MockUnitOfWork::new();
    let mut clock = MockClock::new();
    let mut crypto = MockIdentityCrypto::new();
    let mut rates = MockRateLimiter::new();
    let mut accounts = MockAccountRepository::new();
    let mut otps = MockOtpRepository::new();
    let mut ids = MockIdGenerator::new();
    let mut primary = MockSmsSender::new();
    let mut secondary = MockSmsSender::new();
    let mut analytics = MockAnalyticsRepository::new();
    let dispatch_event = |slot, outcome| match outcome {
        SubmissionOutcome::Accepted => AnalyticsEvent::AuthCodeSent { provider: slot },
        SubmissionOutcome::Rejected => AnalyticsEvent::AuthCodeFailed {
            provider: slot,
            reason: AuthFailure::Rejected,
        },
        SubmissionOutcome::Unavailable => AnalyticsEvent::AuthCodeFailed {
            provider: slot,
            reason: AuthFailure::Unavailable,
        },
        SubmissionOutcome::Unknown => AnalyticsEvent::AuthCodeFailed {
            provider: slot,
            reason: AuthFailure::Unknown,
        },
    };

    crypto.expect_lookup_digest().once().returning(|phone| {
        assert_eq!(phone.expose(), "+989120000001");
        Ok(PHONE)
    });
    crypto.expect_phone_rate_key().once().returning(|phone| {
        assert_eq!(phone.expose(), "+989120000001");
        Ok(PHONE_RATE)
    });
    crypto
        .expect_network_rate_key()
        .once()
        .withf(|ip| *ip == NETWORK)
        .returning(|_| Ok(NETWORK_RATE));
    uow.expect_begin()
        .once()
        .in_sequence(&mut order)
        .returning(move |mode| {
            assert_eq!(mode, TransactionMode::ReadWrite);
            Ok(TxHandle::new(store, mode, 1_u8))
        });
    accounts
        .expect_lock_phone()
        .once()
        .in_sequence(&mut order)
        .returning(move |tx, phone| {
            assert_eq!(*tx.downcast_ref::<u8>(store).unwrap(), 1);
            assert_eq!(phone, PHONE);
            Ok(None)
        });
    accounts.expect_resolve_verified_phone().never();
    clock
        .expect_now()
        .once()
        .in_sequence(&mut order)
        .returning(|| Ok(NOW));
    otps.expect_inspect_send()
        .once()
        .in_sequence(&mut order)
        .returning(move |tx, key, phone, browser, binding| {
            assert_eq!(*tx.downcast_ref::<u8>(store).unwrap(), 1);
            assert_eq!(
                (key, phone, browser, *binding),
                (OPERATION, PHONE, BROWSER, OtpBinding::SignIn)
            );
            Ok(SendInspection::default())
        });
    rates
        .expect_charge_pair()
        .once()
        .in_sequence(&mut order)
        .returning(move |tx, charge| {
            assert_eq!(*tx.downcast_ref::<u8>(store).unwrap(), 1);
            assert_eq!(
                (charge.phone, charge.network, charge.purpose),
                (PHONE_RATE, NETWORK_RATE, RatePurpose::Send)
            );
            assert_eq!((charge.now, charge.policy), (NOW, policy().send()));
            Ok(RateDecision::Allowed)
        });
    ids.expect_next_user_challenge_id()
        .once()
        .in_sequence(&mut order)
        .returning(move || Ok(challenge));
    crypto
        .expect_issue_otp()
        .once()
        .in_sequence(&mut order)
        .returning(|| OtpCode::parse("001234"));
    crypto
        .expect_digest_otp()
        .once()
        .in_sequence(&mut order)
        .returning(move |id, binding, code| {
            assert_eq!(
                (id, *binding, code.expose()),
                (challenge, OtpBinding::SignIn, b"001234")
            );
            Ok(OtpDigest::new([1; 32]))
        });
    otps.expect_issue_challenge()
        .once()
        .in_sequence(&mut order)
        .returning(move |tx, record, now| {
            assert_eq!(*tx.downcast_ref::<u8>(store).unwrap(), 1);
            assert_eq!(
                (record.id, record.browser, record.operation),
                (challenge, BROWSER, OPERATION)
            );
            assert_eq!(
                (record.phone, record.binding, record.digest),
                (PHONE, OtpBinding::SignIn, OtpDigest::new([1; 32]))
            );
            assert_eq!(
                (record.state, record.attempts_left),
                (ChallengeState::Pending, 4)
            );
            assert_eq!(
                (now, record.expires_at, record.resend_at),
                (NOW, NOW + Duration::MINUTE, NOW + Duration::seconds(20))
            );
            Ok(record.clone())
        });
    otps.expect_reserve_dispatch()
        .once()
        .in_sequence(&mut order)
        .returning(move |tx, id, slot, now| {
            assert_eq!(*tx.downcast_ref::<u8>(store).unwrap(), 1);
            assert_eq!((id, slot, now), (challenge, ProviderSlot::Primary, NOW));
            Ok(true)
        });
    uow.expect_commit()
        .once()
        .in_sequence(&mut order)
        .returning(move |mut tx| {
            assert_eq!(tx.take::<u8>(store).unwrap(), 1);
            match commit {
                Commit::Known => Ok(()),
                Commit::Uncertain => {
                    Err(DomainError::unknown_commit(ErrorCode::CommitOutcomeUnknown))
                }
            }
        });

    if matches!(commit, Commit::Known) {
        primary
            .expect_send_otp()
            .once()
            .in_sequence(&mut order)
            .returning(move |message| {
                assert_eq!(message.challenge, challenge);
                assert_eq!(message.recipient.expose(), "+989120000001");
                assert_eq!(message.code.expose(), b"001234");
                assert_eq!(message.expires_at, NOW + Duration::MINUTE);
                first
            });
        uow.expect_begin()
            .once()
            .in_sequence(&mut order)
            .returning(move |mode| {
                assert_eq!(mode, TransactionMode::ReadWrite);
                Ok(TxHandle::new(store, mode, 2_u8))
            });
        otps.expect_record_dispatch()
            .once()
            .in_sequence(&mut order)
            .returning(move |tx, id, slot, outcome| {
                assert_eq!(*tx.downcast_ref::<u8>(store).unwrap(), 2);
                assert_eq!(
                    (id, slot, outcome),
                    (challenge, ProviderSlot::Primary, first)
                );
                Ok(())
            });
        clock
            .expect_now()
            .once()
            .in_sequence(&mut order)
            .returning(move || Ok(after_primary));
        let expected = dispatch_event(ProviderSlot::Primary, first);
        analytics
            .expect_record()
            .once()
            .in_sequence(&mut order)
            .withf(move |_, key, at, event| {
                *key == derive_event_key(&OPERATION, DISPATCH_PRIMARY)
                    && *at == after_primary
                    && *event == expected
            })
            .returning(|_, _, _, _| Ok(()));
        if second.is_some() {
            otps.expect_reserve_dispatch()
                .once()
                .in_sequence(&mut order)
                .returning(move |tx, id, slot, now| {
                    assert_eq!(*tx.downcast_ref::<u8>(store).unwrap(), 2);
                    assert_eq!(
                        (id, slot, now),
                        (challenge, ProviderSlot::Secondary, after_primary)
                    );
                    Ok(true)
                });
        }
        uow.expect_commit()
            .once()
            .in_sequence(&mut order)
            .returning(move |mut tx| {
                assert_eq!(tx.take::<u8>(store).unwrap(), 2);
                Ok(())
            });
    } else {
        primary.expect_send_otp().never();
    }
    if let Some(second) = second {
        secondary
            .expect_send_otp()
            .once()
            .in_sequence(&mut order)
            .returning(move |message| {
                assert_eq!(message.challenge, challenge);
                assert_eq!(message.recipient.expose(), "+989120000001");
                assert_eq!(message.code.expose(), b"001234");
                assert_eq!(message.expires_at, NOW + Duration::MINUTE);
                second
            });
        uow.expect_begin()
            .once()
            .in_sequence(&mut order)
            .returning(move |mode| {
                assert_eq!(mode, TransactionMode::ReadWrite);
                Ok(TxHandle::new(store, mode, 3_u8))
            });
        otps.expect_record_dispatch()
            .once()
            .in_sequence(&mut order)
            .returning(move |tx, id, slot, outcome| {
                assert_eq!(*tx.downcast_ref::<u8>(store).unwrap(), 3);
                assert_eq!(
                    (id, slot, outcome),
                    (challenge, ProviderSlot::Secondary, second)
                );
                Ok(())
            });
        clock
            .expect_now()
            .once()
            .in_sequence(&mut order)
            .returning(move || Ok(after_primary));
        let expected = dispatch_event(ProviderSlot::Secondary, second);
        analytics
            .expect_record()
            .once()
            .in_sequence(&mut order)
            .withf(move |_, key, at, event| {
                *key == derive_event_key(&OPERATION, DISPATCH_SECONDARY)
                    && *at == after_primary
                    && *event == expected
            })
            .returning(|_, _, _, _| Ok(()));
        uow.expect_commit()
            .once()
            .in_sequence(&mut order)
            .returning(move |mut tx| {
                assert_eq!(tx.take::<u8>(store).unwrap(), 3);
                Ok(())
            });
    } else {
        secondary.expect_send_otp().never();
    }

    RequestOtp {
        uow: &uow,
        accounts: &accounts,
        otps: &otps,
        rates: &rates,
        clock: &clock,
        ids: &ids,
        crypto: &crypto,
        analytics: &analytics,
        primary: &primary,
        secondary: &secondary,
        policy: policy(),
    }
    .execute(SendRequest {
        phone: "۰۹۱۲۰۰۰۰۰۰۱",
        browser: BROWSER,
        operation: OPERATION,
        network: NETWORK,
    })
    .await
}

#[tokio::test]
async fn request_reserves_slot_before_send_and_applies_all_outcomes() {
    use SubmissionOutcome::{Accepted, Rejected, Unavailable, Unknown};

    for (primary, secondary) in [(Accepted, None), (Unknown, None)].into_iter().chain(
        [Rejected, Unavailable].into_iter().flat_map(|primary| {
            [Accepted, Rejected, Unavailable, Unknown].map(|secondary| (primary, Some(secondary)))
        }),
    ) {
        let SendResult::Challenge {
            resend_at,
            expires_at,
            step,
            ..
        } = drive(primary, secondary, NOW, Commit::Known).await.unwrap()
        else {
            panic!("expected a persisted challenge");
        };
        let expected = match secondary.unwrap_or(primary) {
            Accepted => SendStep::EnterCode,
            Unknown => SendStep::Uncertain,
            Rejected | Unavailable => SendStep::RetryOrCancel,
        };
        assert_eq!(step, expected);
        assert_eq!(resend_at, NOW + Duration::seconds(20));
        assert_eq!(expires_at, NOW + Duration::MINUTE);
    }
}

#[tokio::test]
async fn expiry_between_slots_never_dispatches_secondary() {
    let result = drive(
        SubmissionOutcome::Rejected,
        None,
        NOW + Duration::MINUTE,
        Commit::Known,
    )
    .await
    .unwrap();
    assert!(matches!(
        result,
        SendResult::Challenge {
            step: SendStep::RetryOrCancel,
            ..
        }
    ));
}

#[tokio::test]
async fn unacknowledged_reservation_sends_nothing() {
    let error = drive(SubmissionOutcome::Unavailable, None, NOW, Commit::Uncertain)
        .await
        .unwrap_err();
    assert_eq!(error.code(), ErrorCode::CommitOutcomeUnknown);
}
