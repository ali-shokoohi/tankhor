use std::net::{IpAddr, Ipv4Addr};

use identity::{
    application::{
        request_otp::{RequestOtp, SendRequest, SendResult},
        verify_otp::{VerifyInput, VerifyOtp, VerifyResult},
    },
    domain::{
        origin::{AccountSection, Intent, Origin, PriorSelection},
        otp::OtpPolicy,
    },
    ports::{
        AccountState, BindingDigest, ChallengeState, IdentityCrypto, OperationKey, OriginClaims,
        OriginRecord, OriginRepository, RatePolicy, SignedOrigin, SubmissionOutcome,
    },
};
use kernel::{
    error::ErrorCode,
    ids::UserChallengeId,
    ports::{
        id_generator::IdGenerator,
        unit_of_work::{TransactionMode, UnitOfWork},
    },
};
use testkit::fakes::{
    clock::FixedClock,
    id_generator::SequenceIdGenerator,
    identity::{
        FakeAccountRepository, FakeAnalyticsRepository, FakeIdentityCrypto, FakeIdentitySmsSender,
        FakeOriginRepository, FakeOtpRepository, FakeRateLimiter, FakeSessionRepository,
        IdentityState, IdentityWrite,
    },
    store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const TTL: Duration = Duration::minutes(2);
const PHONE: &str = "09120001001";
const SAME_PHONE: &str = "+۹۸۹۱۲۰۰۰۱۰۰۱";
const OTHER_PHONE: &str = "09120001002";
const NET_A: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const NET_B: IpAddr = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2));

fn limits(phone_limit: u32, network_limit: u32) -> RatePolicy {
    RatePolicy {
        phone_limit: phone_limit.try_into().unwrap(),
        network_limit: network_limit.try_into().unwrap(),
        window: Duration::minutes(4),
    }
}

struct Code {
    browser: BindingDigest,
    challenge: UserChallengeId,
    origin: SignedOrigin,
    digits: [u8; 6],
}

impl Code {
    fn input<'a>(&'a self, phone: &'a str, network: IpAddr, attempt: u8) -> VerifyInput<'a> {
        VerifyInput {
            phone,
            code: std::str::from_utf8(&self.digits).unwrap(),
            browser: self.browser,
            network,
            challenge: self.challenge,
            operation: OperationKey::new([attempt; 32]),
            origin: &self.origin,
        }
    }
}

struct Fixture {
    store: FakeStore,
    uow: FakeUnitOfWork,
    clock: FixedClock,
    ids: SequenceIdGenerator,
    crypto: FakeIdentityCrypto,
    analytics: FakeAnalyticsRepository,
    accounts: FakeAccountRepository,
    otps: FakeOtpRepository,
    rates: FakeRateLimiter,
    origins: FakeOriginRepository,
    sessions: FakeSessionRepository,
    sms: FakeIdentitySmsSender,
}

impl Fixture {
    fn new() -> Self {
        let store = FakeStore::new();
        Self {
            uow: FakeUnitOfWork::new(store.clone()),
            clock: FixedClock::new(NOW),
            ids: SequenceIdGenerator::new(1),
            crypto: FakeIdentityCrypto::default(),
            analytics: FakeAnalyticsRepository::new(store.clone()),
            accounts: FakeAccountRepository::new(store.clone()),
            otps: FakeOtpRepository::new(store.clone()),
            rates: FakeRateLimiter::new(store.clone()),
            origins: FakeOriginRepository::new(store.clone()),
            sessions: FakeSessionRepository::new(store.clone()),
            sms: FakeIdentitySmsSender::scripted([SubmissionOutcome::Accepted; 8]),
            store,
        }
    }

    fn send(&self, policy: RatePolicy) -> RequestOtp<'_> {
        RequestOtp {
            uow: &self.uow,
            analytics: &self.analytics,
            accounts: &self.accounts,
            otps: &self.otps,
            rates: &self.rates,
            clock: &self.clock,
            ids: &self.ids,
            crypto: &self.crypto,
            primary: &self.sms,
            secondary: &self.sms,
            policy: OtpPolicy::new(TTL, Duration::SECOND, 4.try_into().unwrap(), policy, policy)
                .unwrap(),
        }
    }

    fn verify(&self, rate: RatePolicy) -> VerifyOtp<'_> {
        VerifyOtp {
            uow: &self.uow,
            analytics: &self.analytics,
            accounts: &self.accounts,
            otps: &self.otps,
            sessions: &self.sessions,
            origins: &self.origins,
            rates: &self.rates,
            clock: &self.clock,
            ids: &self.ids,
            crypto: &self.crypto,
            rate,
            session_lifetime: Duration::days(2),
        }
    }

    fn committed(&self) -> IdentityState {
        self.store.try_read_committed().unwrap().identity
    }

    async fn issue(&self, phone: &str, key: u8) -> Code {
        let browser = BindingDigest::new([key; 32]);
        let operation = OperationKey::new([key; 32]);
        let origin_key = OperationKey::new([key + 80; 32]);
        let expires_at = NOW + Duration::MINUTE * 8;
        let origin = self
            .crypto
            .sign_origin(&OriginClaims {
                origin: origin_key,
                browser,
                expires_at,
            })
            .await
            .unwrap();
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        self.origins
            .put_origin(
                &mut tx,
                &OriginRecord {
                    key: origin_key,
                    browser,
                    expires_at,
                    selection: Origin::new(
                        PriorSelection::SafeExit,
                        Intent::Account(AccountSection::Account),
                    )
                    .encode()
                    .unwrap(),
                },
            )
            .await
            .unwrap();
        self.uow.commit(tx).await.unwrap();
        let SendResult::Challenge { id: challenge, .. } = self
            .send(limits(8, 8))
            .execute(SendRequest {
                phone,
                browser,
                operation,
                network: NET_A,
            })
            .await
            .unwrap()
        else {
            panic!("expected a challenge")
        };
        let capture = self.sms.captured();
        let message = capture.last().unwrap();
        assert_eq!(message.challenge, challenge);
        Code {
            browser,
            challenge,
            origin,
            digits: *message.code.expose(),
        }
    }
}

#[tokio::test]
async fn first_verification_creates_one_account_returning_keeps_original() {
    let f = Fixture::new();
    let a = f.issue(PHONE, 1).await;
    let service = f.verify(limits(8, 8));
    assert!(f.committed().accounts.is_empty());
    assert!(matches!(
        service.execute(a.input(PHONE, NET_A, 10)).await.unwrap(),
        VerifyResult::Authenticated { .. }
    ));
    let initial = f.committed();
    assert_eq!(initial.accounts.len(), 1);
    assert_eq!(initial.sessions.len(), 1);
    assert_eq!(initial.dispositions.len(), 1);
    f.clock.advance(Duration::SECOND);
    let b = f.issue(SAME_PHONE, 2).await;
    assert!(matches!(
        service
            .execute(b.input(SAME_PHONE, NET_A, 11))
            .await
            .unwrap(),
        VerifyResult::Authenticated { .. }
    ));
    let returned = f.committed();
    assert_eq!(initial.accounts, returned.accounts);
    assert_eq!(returned.sessions.len(), 2);
    let account = *initial.accounts.keys().next().unwrap();
    assert!(
        returned
            .sessions
            .values()
            .all(|session| session.account == account && session.revoked_at.is_none())
    );
}

#[tokio::test]
async fn send_and_verify_limit_each_number_and_network() {
    let f = Fixture::new();
    let a = f.issue(PHONE, 1).await;
    let b = f.issue(OTHER_PHONE, 2).await;
    let service = f.verify(limits(1, 1));
    let wrong = if a.digits == *b"111111" {
        "222222"
    } else {
        "111111"
    };
    assert!(matches!(
        service
            .execute(VerifyInput {
                code: wrong,
                ..a.input(PHONE, NET_A, 10)
            })
            .await
            .unwrap(),
        VerifyResult::WrongCode
    ));
    for input in [
        a.input(SAME_PHONE, NET_B, 11),
        b.input(OTHER_PHONE, NET_A, 12),
        b.input(OTHER_PHONE, NET_B, 13),
    ] {
        assert!(matches!(
            service.execute(input).await.unwrap(),
            VerifyResult::Throttled { .. }
        ));
    }
    let committed = f.committed();
    assert_eq!(committed.challenges[&a.challenge].attempts_left, 3);
    assert_eq!(committed.challenges[&b.challenge].attempts_left, 4);
    assert!(committed.accounts.is_empty());
    assert!(committed.sessions.is_empty());

    let f = Fixture::new();
    let send = f.send(limits(1, 1));
    let start = |phone, network, key| SendRequest {
        phone,
        network,
        browser: BindingDigest::new([key; 32]),
        operation: OperationKey::new([key; 32]),
    };
    assert!(matches!(
        send.execute(start(PHONE, NET_A, 1)).await.unwrap(),
        SendResult::Challenge { .. }
    ));
    f.clock.advance(Duration::SECOND);
    for request in [
        start(SAME_PHONE, NET_B, 2),
        start(OTHER_PHONE, NET_A, 3),
        start(OTHER_PHONE, NET_B, 4),
    ] {
        assert!(matches!(
            send.execute(request).await.unwrap(),
            SendResult::WaitUntil(_)
        ));
    }
    assert_eq!(f.sms.captured().len(), 1);
}

#[tokio::test]
async fn verify_denies_expiry_at_equality_and_old_proof_replay() {
    let f = Fixture::new();
    let old = f.issue(PHONE, 1).await;
    f.clock.advance(TTL);
    let service = f.verify(limits(8, 8));
    assert!(matches!(
        service.execute(old.input(PHONE, NET_A, 10)).await.unwrap(),
        VerifyResult::Expired
    ));
    assert!(f.committed().accounts.is_empty());
    let fresh = f.issue(PHONE, 2).await;
    assert!(matches!(
        service
            .execute(fresh.input(PHONE, NET_A, 11))
            .await
            .unwrap(),
        VerifyResult::Authenticated { .. }
    ));
    assert!(!matches!(
        service
            .execute(fresh.input(PHONE, NET_A, 12))
            .await
            .unwrap(),
        VerifyResult::Authenticated { .. }
    ));
    assert_eq!(f.committed().sessions.len(), 1);
}

#[tokio::test]
async fn failures_between_writes_roll_back_the_entire_verification() {
    for operation in [
        IdentityWrite::ResolveAccount,
        IdentityWrite::InsertSession,
        IdentityWrite::TakeOrigin,
    ] {
        let f = Fixture::new();
        let code = f.issue(PHONE, 1).await;
        let service = f.verify(limits(8, 8));
        f.store.fail_identity_write(operation);
        assert!(service.execute(code.input(PHONE, NET_A, 10)).await.is_err());
        let rolled_back = f.committed();
        assert_eq!(
            rolled_back.challenges[&code.challenge].state,
            ChallengeState::Pending
        );
        assert!(rolled_back.accounts.is_empty());
        assert!(rolled_back.sessions.is_empty());
        assert!(rolled_back.dispositions.is_empty());
        assert!(matches!(
            service.execute(code.input(PHONE, NET_A, 10)).await.unwrap(),
            VerifyResult::Authenticated { .. }
        ));
    }
}

#[tokio::test]
async fn lost_ack_reconciles_only_the_original_operation_without_another_bearer() {
    let mut f = Fixture::new();
    let code = f.issue(PHONE, 1).await;
    f.uow = f.uow.fail_next_commit_unknown();
    let service = f.verify(limits(8, 8));
    assert_eq!(
        service
            .execute(code.input(PHONE, NET_A, 10))
            .await
            .unwrap_err()
            .code(),
        ErrorCode::CommitOutcomeUnknown
    );
    let committed = f.committed();
    assert_eq!(committed.accounts.len(), 1);
    assert_eq!(committed.sessions.len(), 1);
    let disposition = committed.dispositions.values().next().unwrap();
    assert!(
        matches!(service.execute(code.input(PHONE, NET_A, 10)).await.unwrap(), VerifyResult::AlreadyCommitted { action_key } if action_key == disposition.action_key)
    );
    assert!(!matches!(
        service.execute(code.input(PHONE, NET_A, 11)).await.unwrap(),
        VerifyResult::AlreadyCommitted { .. } | VerifyResult::Authenticated { .. }
    ));
    assert_eq!(f.committed().sessions, committed.sessions);
}

#[tokio::test]
async fn non_active_accounts_do_not_enter_ordinary_sign_in() {
    for ordinal in 0..3 {
        let f = Fixture::new();
        let existing = f.issue(PHONE, 1).await;
        let service = f.verify(limits(8, 8));
        assert!(matches!(
            service
                .execute(existing.input(PHONE, NET_A, 10))
                .await
                .unwrap(),
            VerifyResult::Authenticated { .. }
        ));
        f.clock.advance(Duration::SECOND);
        let old = f.issue(PHONE, 2).await;
        let state = match ordinal {
            0 => AccountState::PendingDeletion(f.ids.next_deletion_request_id().await.unwrap()),
            1 => AccountState::Blocked,
            _ => AccountState::Deactivated,
        };
        f.store.seed(|snapshot| {
            snapshot
                .identity
                .accounts
                .values_mut()
                .next()
                .unwrap()
                .state = state;
        });
        assert!(!matches!(
            service.execute(old.input(PHONE, NET_A, 11)).await.unwrap(),
            VerifyResult::Authenticated { .. }
        ));
        let committed = f.committed();
        assert_eq!(committed.accounts.values().next().unwrap().state, state);
        assert_eq!(committed.sessions.len(), 1);
        assert_eq!(committed.dispositions.len(), 1);
    }
}
