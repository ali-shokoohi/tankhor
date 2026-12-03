//! In-crate observation-path tests for `RequestOtp::execute`: cooldown, restore binding,
//! dispatch-state presentation and admission conflicts. The authoritative witnesses
//! remain the `testkit` mock/fake drivers; these mirror the remaining branches so the
//! package coverage floor measures the real decision logic.
use std::net::{IpAddr, Ipv4Addr};

use identity::{
    application::request_otp::{RequestOtp, SendRequest, SendResult, SendStep},
    domain::otp::OtpPolicy,
    ports::{
        AccountRecord, BindingDigest, ChallengeRecord, ChallengeState, DispatchState,
        EncryptedPhone, MockAccountRepository, MockAnalyticsRepository, MockIdentityCrypto,
        MockOtpRepository, MockRateLimiter, MockSmsSender, NetworkRateKey, OperationKey,
        OtpBinding, OtpDigest, PhoneDigest, PhoneRateKey, Preferences, ProviderSlot, RateDecision,
        RatePolicy, RatePurpose, SendInspection, SubmissionOutcome,
    },
};
use kernel::{
    error::ErrorCode,
    ids::{AccountId, DeletionRequestId, UserChallengeId},
    locale::{Locale, Theme},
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

fn challenge_id(nth: u8) -> UserChallengeId {
    format!("019a53a0-0000-7000-8000-0000000000{nth:02x}")
        .parse()
        .unwrap()
}

fn account_id() -> AccountId {
    "019a53a0-0000-7000-8000-000000000061".parse().unwrap()
}

fn deletion_id() -> DeletionRequestId {
    "019a53a0-0000-7000-8000-000000000062".parse().unwrap()
}

fn record(nth: u8, state: ChallengeState, expires_at: OffsetDateTime) -> ChallengeRecord {
    ChallengeRecord {
        id: challenge_id(nth),
        phone: PHONE,
        browser: BROWSER,
        binding: OtpBinding::SignIn,
        digest: OtpDigest::new([1; 32]),
        expires_at,
        resend_at: NOW + Duration::MINUTE,
        attempts_left: 3,
        state,
        operation: OPERATION,
    }
}

fn account(state: identity::ports::AccountState) -> AccountRecord {
    AccountRecord {
        id: account_id(),
        phone: identity::ports::PhoneRecord {
            digest: PHONE,
            encrypted: EncryptedPhone::from_envelope(vec![7; 64]),
        },
        state,
        generation: 1,
        phone_version: 2,
        version: 3,
        preferences: Preferences {
            locale: Locale::Fa,
            theme: Theme::System,
        },
    }
}

struct Fixture {
    uow: MockUnitOfWork,
    accounts: MockAccountRepository,
    otps: MockOtpRepository,
    rates: MockRateLimiter,
    clock: MockClock,
    ids: MockIdGenerator,
    crypto: MockIdentityCrypto,
    analytics: MockAnalyticsRepository,
    primary: MockSmsSender,
    secondary: MockSmsSender,
}

impl Fixture {
    fn new() -> Self {
        let store = StoreId::new();
        let mut uow = MockUnitOfWork::new();
        uow.expect_begin()
            .once()
            .withf(|mode| *mode == TransactionMode::ReadWrite)
            .returning(move |mode| Ok(TxHandle::new(store, mode, ())));
        let mut crypto = MockIdentityCrypto::new();
        crypto
            .expect_lookup_digest()
            .once()
            .returning(|_| Ok(PHONE));
        crypto
            .expect_phone_rate_key()
            .once()
            .returning(|_| Ok(PHONE_RATE));
        crypto
            .expect_network_rate_key()
            .once()
            .returning(|_| Ok(NETWORK_RATE));
        let mut clock = MockClock::new();
        clock.expect_now().once().returning(|| Ok(NOW));
        Self {
            uow,
            accounts: MockAccountRepository::new(),
            otps: MockOtpRepository::new(),
            rates: MockRateLimiter::new(),
            clock,
            ids: MockIdGenerator::new(),
            crypto,
            analytics: MockAnalyticsRepository::new(),
            primary: MockSmsSender::new(),
            secondary: MockSmsSender::new(),
        }
    }

    fn services(&self) -> RequestOtp<'_> {
        RequestOtp {
            uow: &self.uow,
            accounts: &self.accounts,
            otps: &self.otps,
            rates: &self.rates,
            clock: &self.clock,
            ids: &self.ids,
            crypto: &self.crypto,
            analytics: &self.analytics,
            primary: &self.primary,
            secondary: &self.secondary,
            policy: policy(),
        }
    }

    async fn send(&self) -> Result<SendResult, kernel::error::DomainError> {
        self.services()
            .execute(SendRequest {
                phone: "09120000001",
                browser: BROWSER,
                operation: OPERATION,
                network: NETWORK,
            })
            .await
    }
}

#[tokio::test]
async fn cooldown_within_resend_window_waits_without_charging() {
    let mut f = Fixture::new();
    f.accounts
        .expect_lock_phone()
        .once()
        .returning(|_, _| Ok(None));
    f.otps
        .expect_inspect_send()
        .once()
        .withf(|_, _, _, _, binding| *binding == OtpBinding::SignIn)
        .returning(|_, _, _, _, _| {
            Ok(SendInspection::New {
                resend_at: Some(NOW + Duration::seconds(45)),
            })
        });
    f.rates.expect_charge_pair().never();
    f.uow.expect_commit().once().returning(|_| Ok(()));
    f.uow.expect_rollback().never();
    assert_eq!(
        f.send().await.unwrap(),
        SendResult::WaitUntil(NOW + Duration::seconds(45))
    );
}

#[tokio::test]
async fn pending_restore_binding_observes_the_existing_challenge() {
    let mut f = Fixture::new();
    let request = deletion_id();
    f.accounts
        .expect_lock_phone()
        .once()
        .returning(move |_, _| {
            Ok(Some(account(
                identity::ports::AccountState::PendingDeletion(request),
            )))
        });
    let stale = record(1, ChallengeState::Superseded, NOW);
    f.otps
        .expect_inspect_send()
        .once()
        .withf(move |_, _, _, _, binding| *binding == OtpBinding::PendingRestore(request))
        .returning(move |_, _, _, _, _| Ok(SendInspection::Existing(Box::new(stale.clone()))));
    f.rates.expect_charge_pair().never();
    f.uow.expect_commit().once().returning(|_| Ok(()));
    let SendResult::Challenge { step, id, .. } = f.send().await.unwrap() else {
        panic!("existing challenge must be presented, not re-issued");
    };
    assert_eq!(step, SendStep::RetryOrCancel);
    assert_eq!(id, challenge_id(1));
}

#[tokio::test]
async fn exhausted_dispatches_present_the_secondary_slot() {
    let mut f = Fixture::new();
    f.accounts
        .expect_lock_phone()
        .once()
        .returning(|_, _| Ok(None));
    let live = record(2, ChallengeState::Pending, NOW + Duration::minutes(2));
    f.otps
        .expect_inspect_send()
        .once()
        .returning(move |_, _, _, _, _| Ok(SendInspection::Existing(Box::new(live.clone()))));
    f.otps
        .expect_dispatch_state()
        .once()
        .withf(|_, id, slot| *id == challenge_id(2) && *slot == ProviderSlot::Primary)
        .returning(|_, _, _| Ok(Some(DispatchState::Recorded(SubmissionOutcome::Rejected))));
    f.otps
        .expect_dispatch_state()
        .once()
        .withf(|_, _, slot| *slot == ProviderSlot::Secondary)
        .returning(|_, _, _| Ok(Some(DispatchState::Recorded(SubmissionOutcome::Unknown))));
    f.uow.expect_commit().once().returning(|_| Ok(()));
    assert!(matches!(
        f.send().await.unwrap(),
        SendResult::Challenge { .. }
    ));
}

#[tokio::test]
async fn secondary_still_in_flight_reports_in_flight() {
    let mut f = Fixture::new();
    f.accounts
        .expect_lock_phone()
        .once()
        .returning(|_, _| Ok(None));
    let live = record(3, ChallengeState::Pending, NOW + Duration::minutes(2));
    f.otps
        .expect_inspect_send()
        .once()
        .returning(move |_, _, _, _, _| Ok(SendInspection::Existing(Box::new(live.clone()))));
    f.otps.expect_dispatch_state().once().returning(|_, _, _| {
        Ok(Some(DispatchState::Recorded(
            SubmissionOutcome::Unavailable,
        )))
    });
    f.otps
        .expect_dispatch_state()
        .once()
        .returning(|_, _, _| Ok(Some(DispatchState::Reserved)));
    f.uow.expect_commit().once().returning(|_| Ok(()));
    assert!(matches!(
        f.send().await.unwrap(),
        SendResult::Challenge { .. }
    ));
}

#[tokio::test]
async fn primary_accepted_presentation_short_circuits_the_secondary() {
    let mut f = Fixture::new();
    f.accounts
        .expect_lock_phone()
        .once()
        .returning(|_, _| Ok(None));
    let live = record(4, ChallengeState::Pending, NOW + Duration::minutes(2));
    f.otps
        .expect_inspect_send()
        .once()
        .returning(move |_, _, _, _, _| Ok(SendInspection::Existing(Box::new(live.clone()))));
    f.otps
        .expect_dispatch_state()
        .once()
        .returning(|_, _, _| Ok(Some(DispatchState::Recorded(SubmissionOutcome::Accepted))));
    f.otps.expect_dispatch_state().never();
    f.uow.expect_commit().once().returning(|_| Ok(()));
    assert!(matches!(
        f.send().await.unwrap(),
        SendResult::Challenge { .. }
    ));
}

#[tokio::test]
async fn unrecorded_dispatch_stays_in_flight() {
    let mut f = Fixture::new();
    f.accounts
        .expect_lock_phone()
        .once()
        .returning(|_, _| Ok(None));
    let live = record(5, ChallengeState::Pending, NOW + Duration::minutes(2));
    f.otps
        .expect_inspect_send()
        .once()
        .returning(move |_, _, _, _, _| Ok(SendInspection::Existing(Box::new(live.clone()))));
    f.otps
        .expect_dispatch_state()
        .once()
        .returning(|_, _, _| Ok(None));
    f.uow.expect_commit().once().returning(|_| Ok(()));
    assert!(matches!(
        f.send().await.unwrap(),
        SendResult::Challenge { .. }
    ));
}

#[tokio::test]
async fn lost_dispatch_reservation_conflicts_and_rolls_back() {
    let mut f = Fixture::new();
    f.accounts
        .expect_lock_phone()
        .once()
        .returning(|_, _| Ok(None));
    f.otps
        .expect_inspect_send()
        .once()
        .returning(|_, _, _, _, _| Ok(SendInspection::New { resend_at: None }));
    f.rates
        .expect_charge_pair()
        .once()
        .withf(|_, charge| {
            (charge.phone, charge.network, charge.purpose)
                == (PHONE_RATE, NETWORK_RATE, RatePurpose::Send)
        })
        .returning(|_, _| Ok(RateDecision::Allowed));
    f.ids
        .expect_next_user_challenge_id()
        .once()
        .returning(|| Ok(challenge_id(6)));
    f.crypto
        .expect_issue_otp()
        .once()
        .returning(|| identity::ports::OtpCode::parse("001234"));
    f.crypto
        .expect_digest_otp()
        .once()
        .returning(|_, _, _| Ok(OtpDigest::new([2; 32])));
    let fresh = record(6, ChallengeState::Pending, NOW + Duration::minutes(2));
    f.otps
        .expect_issue_challenge()
        .once()
        .returning(move |_, _, _| Ok(fresh.clone()));
    f.otps
        .expect_reserve_dispatch()
        .once()
        .withf(|_, id, slot, _| *id == challenge_id(6) && *slot == ProviderSlot::Primary)
        .returning(|_, _, _, _| Ok(false));
    f.uow.expect_rollback().once().returning(|_| Ok(()));
    f.uow.expect_commit().never();
    let error = f.send().await.unwrap_err();
    assert_eq!(error.code(), ErrorCode::StaleRevision);
}

#[tokio::test]
async fn concurrent_challenge_under_a_reused_key_is_re_observed() {
    let mut f = Fixture::new();
    f.accounts
        .expect_lock_phone()
        .once()
        .returning(|_, _| Ok(None));
    f.otps
        .expect_inspect_send()
        .once()
        .returning(move |_, _, _, _, _| Ok(SendInspection::New { resend_at: None }));
    f.rates
        .expect_charge_pair()
        .once()
        .returning(|_, _| Ok(RateDecision::Allowed));
    f.ids
        .expect_next_user_challenge_id()
        .once()
        .returning(|| Ok(challenge_id(7)));
    f.crypto
        .expect_issue_otp()
        .once()
        .returning(|| identity::ports::OtpCode::parse("001234"));
    f.crypto
        .expect_digest_otp()
        .once()
        .returning(|_, _, _| Ok(OtpDigest::new([3; 32])));
    // The store already holds a different challenge under the same operation key.
    let other = record(8, ChallengeState::Pending, NOW + Duration::minutes(2));
    let issued = other.clone();
    f.otps
        .expect_issue_challenge()
        .once()
        .returning(move |_, _, _| Ok(issued.clone()));
    f.otps
        .expect_dispatch_state()
        .once()
        .returning(move |_, id, _| {
            assert_eq!(id, other.id);
            Ok(Some(DispatchState::Recorded(SubmissionOutcome::Accepted)))
        });
    f.otps.expect_reserve_dispatch().never();
    f.uow.expect_commit().once().returning(|_| Ok(()));
    let result = f.send().await.unwrap();
    assert_eq!(
        result,
        SendResult::Challenge {
            id: challenge_id(8),
            expires_at: NOW + Duration::minutes(2),
            resend_at: NOW + Duration::MINUTE,
            step: SendStep::EnterCode,
        }
    );
}
