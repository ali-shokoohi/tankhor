//! T065: drive `VerifyChangeOtp` on one shared `FakeStore`. The service module does not
//! exist until T066, so this driver is registered and produces an intended compile-only RED.
use std::net::{IpAddr, Ipv4Addr};

use identity::{
    application::{
        request_otp::{RequestOtp, SendRequest, SendResult},
        verify_change_otp::{ChangeVerifyInput, ChangeVerifyResult, VerifyChangeOtp},
        verify_otp::{VerifyInput, VerifyOtp},
    },
    domain::{
        origin::{AccountSection, Intent, Origin, PriorSelection},
        otp::OtpPolicy,
        phone::normalize_phone,
    },
    ports::{
        BindingDigest, ChallengeRecord, ChallengeState, ChangeProofId, ChangeScope, IdentityCrypto,
        OperationKey, OriginClaims, OriginRecord, OriginRepository, OtpBinding, OtpCode,
        OtpRepository, RatePolicy, SubmissionOutcome,
    },
};
use kernel::{
    ids::{AccountId, UserChallengeId},
    ports::unit_of_work::{TransactionMode, UnitOfWork},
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
const CODE: &str = "135791";
const NET_A: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const PROOF_LIFETIME: Duration = Duration::minutes(10);

fn limits(phone_limit: u32, network_limit: u32) -> RatePolicy {
    RatePolicy {
        phone_limit: phone_limit.try_into().unwrap(),
        network_limit: network_limit.try_into().unwrap(),
        window: Duration::minutes(4),
    }
}

fn cid(n: u8) -> UserChallengeId {
    format!("019a53a0-0000-7000-8000-0000000000{n:02x}")
        .parse()
        .unwrap()
}

fn input(challenge: UserChallengeId, browser: BindingDigest) -> ChangeVerifyInput<'static> {
    ChangeVerifyInput {
        phone: PHONE,
        code: CODE,
        browser,
        network: NET_A,
        challenge,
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

    fn change(&self) -> VerifyChangeOtp<'_> {
        VerifyChangeOtp {
            uow: &self.uow,
            otps: &self.otps,
            rates: &self.rates,
            clock: &self.clock,
            crypto: &self.crypto,
            rate: limits(8, 8),
            proof_lifetime: PROOF_LIFETIME,
        }
    }

    fn committed(&self) -> IdentityState {
        self.store.try_read_committed().unwrap().identity
    }

    async fn phone_digest(&self) -> identity::ports::PhoneDigest {
        self.crypto
            .lookup_digest(&normalize_phone(PHONE).unwrap())
            .await
            .unwrap()
    }

    /// Seed a pending challenge with the given binding directly (the change-purpose
    /// issuance path is delivered at T066/T069); returns the stored digest.
    async fn seed(
        &self,
        challenge: UserChallengeId,
        browser: BindingDigest,
        binding: OtpBinding,
        operation: OperationKey,
        lifetime: Duration,
        attempts: u32,
    ) -> identity::ports::OtpDigest {
        let digest = self
            .crypto
            .digest_otp(challenge, &binding, &OtpCode::parse(CODE).unwrap())
            .await
            .unwrap();
        let record = ChallengeRecord {
            id: challenge,
            phone: self.phone_digest().await,
            browser,
            binding,
            digest,
            expires_at: NOW + lifetime,
            resend_at: NOW + Duration::seconds(60),
            attempts_left: attempts,
            state: ChallengeState::Pending,
            operation,
        };
        let mut tx = self.uow.begin(TransactionMode::ReadWrite).await.unwrap();
        self.otps
            .issue_challenge(&mut tx, &record, NOW)
            .await
            .unwrap();
        self.uow.commit(tx).await.unwrap();
        digest
    }

    /// Create one account and one live session through the real sign-in services, so the
    /// change verification proves it leaves those counts untouched.
    async fn bootstrap(&self) -> AccountId {
        let browser = BindingDigest::new([1; 32]);
        let operation = OperationKey::new([1; 32]);
        let origin_key = OperationKey::new([81; 32]);
        let expires_at = NOW + Duration::minutes(8);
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
            .request()
            .execute(SendRequest {
                phone: PHONE,
                browser,
                operation,
                network: NET_A,
            })
            .await
            .unwrap()
        else {
            panic!("expected a challenge")
        };
        let digits = *self.sms.captured().last().unwrap().code.expose();
        let verify = VerifyOtp {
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
            rate: limits(8, 8),
            session_lifetime: Duration::days(2),
        };
        verify
            .execute(VerifyInput {
                phone: PHONE,
                code: std::str::from_utf8(&digits).unwrap(),
                browser,
                network: NET_A,
                challenge,
                operation: OperationKey::new([2; 32]),
                origin: &origin,
            })
            .await
            .unwrap();
        *self.committed().accounts.keys().next().unwrap()
    }

    fn request(&self) -> RequestOtp<'_> {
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
            policy: OtpPolicy::new(
                TTL,
                Duration::SECOND,
                4.try_into().unwrap(),
                limits(8, 8),
                limits(8, 8),
            )
            .unwrap(),
        }
    }
}

#[tokio::test]
async fn records_one_bound_proof_without_new_account_or_session() {
    let f = Fixture::new();
    let account = f.bootstrap().await;
    let baseline = f.committed();
    assert_eq!(baseline.accounts.len(), 1);
    assert_eq!(baseline.sessions.len(), 1);
    let phone = f.phone_digest().await;
    let scope = ChangeScope {
        account,
        phone_version: 0,
        phone,
        flow: OperationKey::new([9; 32]),
    };
    let bindings = [
        OtpBinding::OldPhone(scope),
        OtpBinding::NewPhone(scope),
        OtpBinding::ReviewedReplacement {
            case: OperationKey::new([7; 32]),
            scope,
        },
    ];
    let mut seen = 0;
    for (i, binding) in bindings.into_iter().enumerate() {
        let i = u8::try_from(i).expect("three change scopes");
        let challenge = cid(0x11 + i);
        let browser = BindingDigest::new([0x40 + i; 32]);
        let operation = OperationKey::new([0x50 + i; 32]);
        let digest = f
            .seed(
                challenge,
                browser,
                binding,
                operation,
                Duration::minutes(5),
                3,
            )
            .await;
        let expected = ChangeProofId::new(*digest.as_bytes());
        let ChangeVerifyResult::Recorded {
            proof,
            binding: bound,
        } = f.change().execute(input(challenge, browser)).await.unwrap()
        else {
            panic!("expected a recorded proof")
        };
        assert_eq!(proof, expected);
        assert_eq!(bound, binding);
        seen += 1;
        let c = f.committed();
        assert_eq!(
            c.proofs.len(),
            seen,
            "exactly one proof per successful verify"
        );
        let record = c.proofs.get(&expected).unwrap();
        assert_eq!(record.binding, binding);
        assert!(
            record.consumed_at.is_none(),
            "proof must be fresh and unused"
        );
        assert_eq!(record.expires_at, NOW + PROOF_LIFETIME);
        assert_eq!(c.challenges[&challenge].state, ChallengeState::Consumed);
        assert_eq!(c.accounts.len(), 1);
        assert_eq!(c.sessions.len(), 1);
        assert!(c.sessions.values().all(|s| s.revoked_at.is_none()));
    }
}

#[tokio::test]
async fn sign_in_challenge_yields_no_change_proof() {
    let f = Fixture::new();
    let challenge = cid(0x11);
    let browser = BindingDigest::new([0x40; 32]);
    f.seed(
        challenge,
        browser,
        OtpBinding::SignIn,
        OperationKey::new([0x50; 32]),
        Duration::minutes(5),
        3,
    )
    .await;
    let res = f.change().execute(input(challenge, browser)).await.unwrap();
    assert!(matches!(res, ChangeVerifyResult::InvalidProof));
    let c = f.committed();
    assert!(c.proofs.is_empty());
    assert_eq!(c.challenges[&challenge].state, ChallengeState::Pending);
}

#[tokio::test]
async fn wrong_browser_expiry_or_replay_refused() {
    // Wrong browser.
    let f = Fixture::new();
    let challenge = cid(0x11);
    let seed_browser = BindingDigest::new([0x40; 32]);
    f.seed(
        challenge,
        seed_browser,
        OtpBinding::OldPhone(ChangeScope {
            account: "019a53a0-0000-7000-8000-000000000099"
                .parse::<AccountId>()
                .unwrap(),
            phone_version: 0,
            phone: f.phone_digest().await,
            flow: OperationKey::new([9; 32]),
        }),
        OperationKey::new([0x50; 32]),
        Duration::minutes(5),
        3,
    )
    .await;
    let res = f
        .change()
        .execute(input(challenge, BindingDigest::new([0xEE; 32])))
        .await
        .unwrap();
    assert!(matches!(res, ChangeVerifyResult::InvalidProof));
    assert!(f.committed().proofs.is_empty());

    // Expired.
    let f = Fixture::new();
    let challenge = cid(0x21);
    let browser = BindingDigest::new([0x41; 32]);
    f.seed(
        challenge,
        browser,
        OtpBinding::OldPhone(ChangeScope {
            account: "019a53a0-0000-7000-8000-000000000099"
                .parse::<AccountId>()
                .unwrap(),
            phone_version: 0,
            phone: f.phone_digest().await,
            flow: OperationKey::new([9; 32]),
        }),
        OperationKey::new([0x51; 32]),
        Duration::seconds(10),
        3,
    )
    .await;
    f.clock.advance(Duration::seconds(60));
    let res = f.change().execute(input(challenge, browser)).await.unwrap();
    assert!(matches!(res, ChangeVerifyResult::Expired));
    assert!(f.committed().proofs.is_empty());

    // Replay after a recorded proof.
    let f = Fixture::new();
    let challenge = cid(0x31);
    let browser = BindingDigest::new([0x42; 32]);
    let scope = ChangeScope {
        account: "019a53a0-0000-7000-8000-000000000099"
            .parse::<AccountId>()
            .unwrap(),
        phone_version: 0,
        phone: f.phone_digest().await,
        flow: OperationKey::new([9; 32]),
    };
    f.seed(
        challenge,
        browser,
        OtpBinding::OldPhone(scope),
        OperationKey::new([0x52; 32]),
        Duration::minutes(5),
        3,
    )
    .await;
    assert!(matches!(
        f.change().execute(input(challenge, browser)).await.unwrap(),
        ChangeVerifyResult::Recorded { .. }
    ));
    let replay = f.change().execute(input(challenge, browser)).await.unwrap();
    assert!(matches!(replay, ChangeVerifyResult::InvalidProof));
    assert_eq!(
        f.committed().proofs.len(),
        1,
        "replay cannot add a second proof"
    );
}

#[tokio::test]
async fn fault_before_proof_rolls_back_consumption() {
    let f = Fixture::new();
    let challenge = cid(0x11);
    let browser = BindingDigest::new([0x40; 32]);
    f.seed(
        challenge,
        browser,
        OtpBinding::OldPhone(ChangeScope {
            account: "019a53a0-0000-7000-8000-000000000099"
                .parse::<AccountId>()
                .unwrap(),
            phone_version: 0,
            phone: f.phone_digest().await,
            flow: OperationKey::new([9; 32]),
        }),
        OperationKey::new([0x50; 32]),
        Duration::minutes(5),
        3,
    )
    .await;
    f.store.fail_identity_write(IdentityWrite::ChangeProof);
    assert!(f.change().execute(input(challenge, browser)).await.is_err());
    let c = f.committed();
    assert!(c.proofs.is_empty());
    assert_eq!(
        c.challenges[&challenge].state,
        ChallengeState::Pending,
        "a failed proof write must roll back the challenge consumption"
    );
}
