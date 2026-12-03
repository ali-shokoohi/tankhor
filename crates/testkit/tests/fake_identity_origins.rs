use std::{
    collections::BTreeSet,
    net::{IpAddr, Ipv4Addr},
};

use identity::{
    application::{
        access::CurrentAccount,
        origins::OriginFlows,
        request_otp::{RequestOtp, SendRequest, SendResult},
        verify_otp::{VerifyInput, VerifyOtp, VerifyResult},
    },
    domain::{
        origin::{Effect, Intent, ItemRef, Origin, PriorSelection},
        otp::OtpPolicy,
    },
    ports::{
        Bearer, BindingDigest, IdentityCrypto, OperationKey, RatePolicy, SessionRepository,
        SignedOrigin, SubmissionOutcome,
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
    },
    store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const FLOW: BindingDigest = BindingDigest::new([1; 32]);
const PHONE: &str = "09120001001";
const NETWORK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const ORIGIN_TTL: Duration = Duration::minutes(3);

struct Fixture {
    store: FakeStore,
    uow: FakeUnitOfWork,
    clock: FixedClock,
    ids: SequenceIdGenerator,
    crypto: FakeIdentityCrypto,
    analytics: FakeAnalyticsRepository,
    accounts: FakeAccountRepository,
    otps: FakeOtpRepository,
    sessions: FakeSessionRepository,
    origins: FakeOriginRepository,
    rates: FakeRateLimiter,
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
            sessions: FakeSessionRepository::new(store.clone()),
            origins: FakeOriginRepository::new(store.clone()),
            rates: FakeRateLimiter::new(store.clone()),
            sms: FakeIdentitySmsSender::scripted([SubmissionOutcome::Accepted; 4]),
            store,
        }
    }

    fn flows(&self) -> OriginFlows<'_> {
        OriginFlows {
            uow: &self.uow,
            analytics: &self.analytics,
            origins: &self.origins,
            clock: &self.clock,
            crypto: &self.crypto,
        }
    }

    fn access(&self) -> CurrentAccount<'_> {
        CurrentAccount {
            uow: &self.uow,
            accounts: &self.accounts,
            sessions: &self.sessions,
            clock: &self.clock,
            crypto: &self.crypto,
        }
    }

    fn verifier(&self) -> VerifyOtp<'_> {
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
            rate: rate(),
            session_lifetime: Duration::days(1),
        }
    }

    async fn flow(&self, origin: &Origin) -> (SignedOrigin, UserChallengeId, [u8; 6]) {
        let reference = self
            .flows()
            .capture(FLOW, origin, ORIGIN_TTL)
            .await
            .unwrap();
        let request = RequestOtp {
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
                Duration::minutes(2),
                Duration::SECOND,
                3.try_into().unwrap(),
                rate(),
                rate(),
            )
            .unwrap(),
        };
        let SendResult::Challenge { id, .. } = request
            .execute(SendRequest {
                phone: PHONE,
                browser: FLOW,
                operation: OperationKey::new([2; 32]),
                network: NETWORK,
            })
            .await
            .unwrap()
        else {
            panic!("expected a challenge")
        };
        let capture = self.sms.captured();
        let message = capture.last().unwrap();
        assert_eq!(message.challenge, id);
        (reference, id, *message.code.expose())
    }
}

fn rate() -> RatePolicy {
    RatePolicy {
        phone_limit: 4.try_into().unwrap(),
        network_limit: 4.try_into().unwrap(),
        window: Duration::minutes(5),
    }
}

fn input<'a>(
    reference: &'a SignedOrigin,
    challenge: UserChallengeId,
    digits: &'a [u8; 6],
) -> VerifyInput<'a> {
    VerifyInput {
        phone: PHONE,
        code: std::str::from_utf8(digits).unwrap(),
        browser: FLOW,
        network: NETWORK,
        challenge,
        operation: OperationKey::new([3; 32]),
        origin: reference,
    }
}

fn garment() -> ItemRef {
    ItemRef::new([4; 16])
}

fn save_origin() -> Origin {
    Origin::new(
        PriorSelection::Garment(garment()),
        Intent::SetAside(garment()),
    )
}

#[tokio::test]
async fn verify_and_cancel_commit_only_one_disposition() {
    for (origin, expected) in [
        (save_origin(), PriorSelection::Garment(garment())),
        (
            Origin::new(PriorSelection::SafeExit, Intent::CreateProject),
            PriorSelection::SafeExit,
        ),
    ] {
        let fixture = Fixture::new();
        let (reference, challenge, digits) = fixture.flow(&origin).await;
        let verify = fixture.verifier();
        let flow = fixture.flows();
        let (cancel, verified) = tokio::join!(
            flow.cancel(FLOW, &reference),
            verify.execute(input(&reference, challenge, &digits))
        );
        let state = fixture.store.try_read_committed().unwrap().identity;
        assert_eq!(state.dispositions.len(), 1);
        if let Ok(previous) = cancel {
            assert_eq!(previous, expected);
            assert!(!matches!(verified, Ok(VerifyResult::Authenticated { .. })));
            assert!(state.accounts.is_empty() && state.sessions.is_empty());
        } else {
            assert!(matches!(verified, Ok(VerifyResult::Authenticated { .. })));
            assert_eq!(state.sessions.len(), 1);
        }
    }
}

#[tokio::test]
async fn committed_handoff_retry_keeps_one_save_key_and_rechecks_access() {
    let fixture = Fixture::new();
    let (reference, challenge, digits) = fixture.flow(&save_origin()).await;
    let VerifyResult::Authenticated {
        account,
        bearer,
        action_key,
        ..
    } = fixture
        .verifier()
        .execute(input(&reference, challenge, &digits))
        .await
        .unwrap()
    else {
        panic!("expected authentication")
    };
    let access = fixture.access();
    let flows = fixture.flows();
    let allows = |subject: AccountId, intent: &Intent, effect: Effect| {
        subject == account && *intent == Intent::SetAside(garment()) && effect == Effect::SaveOnce
    };
    assert!(
        flows
            .resume(&access, FLOW, &reference, &bearer, |_, _, _| false)
            .await
            .is_err()
    );
    let mut effects = BTreeSet::new();
    for _ in 0..2 {
        let handoff = flows
            .resume(&access, FLOW, &reference, &bearer, allows)
            .await
            .unwrap();
        assert_eq!(handoff.action_key, action_key);
        assert_eq!(handoff.intent, Intent::SetAside(garment()));
        effects.insert((handoff.account.to_string(), handoff.action_key));
    }
    assert_eq!(effects.len(), 1);
    assert!(
        flows
            .resume(
                &access,
                FLOW,
                &reference,
                &Bearer::from_bytes([0; 32]),
                allows
            )
            .await
            .is_err()
    );
    let active = access.execute(Some(&bearer)).await.unwrap().unwrap();
    assert_eq!(active.account, account);
    let mut tx = fixture.uow.begin(TransactionMode::ReadWrite).await.unwrap();
    let digest = fixture.crypto.digest_bearer(&bearer).await.unwrap();
    let session = fixture
        .sessions
        .find_session(&mut tx, digest)
        .await
        .unwrap()
        .unwrap();
    fixture
        .sessions
        .revoke_session(&mut tx, session.id, NOW)
        .await
        .unwrap();
    fixture.uow.commit(tx).await.unwrap();
    assert!(access.execute(Some(&bearer)).await.unwrap().is_none());
    assert!(
        flows
            .resume(&access, FLOW, &reference, &bearer, allows)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn wrong_flow_tamper_and_exact_expiry_refuse_without_taking_origin() {
    let fixture = Fixture::new();
    let flow = fixture.flows();
    let reference = flow
        .capture(FLOW, &save_origin(), ORIGIN_TTL)
        .await
        .unwrap();
    let mut tampered = reference.expose().to_vec();
    tampered[0] ^= 1;
    for different_flow in [BindingDigest::new([5; 32]), BindingDigest::new([6; 32])] {
        assert!(flow.cancel(different_flow, &reference).await.is_err());
    }
    assert!(
        flow.cancel(FLOW, &SignedOrigin::from_envelope(tampered))
            .await
            .is_err()
    );
    fixture.clock.advance(ORIGIN_TTL);
    assert!(flow.cancel(FLOW, &reference).await.is_err());
    assert!(
        fixture
            .store
            .try_read_committed()
            .unwrap()
            .identity
            .dispositions
            .is_empty()
    );
}

#[tokio::test]
async fn auth_handoff_reaches_review_or_consent_without_implicitly_acting() {
    for (intent, wanted) in [
        (
            Intent::PermanentPhoto(garment()),
            Effect::RequirePhotoConsent,
        ),
        (Intent::CreateProject, Effect::Review),
    ] {
        let fixture = Fixture::new();
        let (reference, challenge, digits) = fixture
            .flow(&Origin::new(PriorSelection::SafeExit, intent.clone()))
            .await;
        let VerifyResult::Authenticated { bearer, .. } = fixture
            .verifier()
            .execute(input(&reference, challenge, &digits))
            .await
            .unwrap()
        else {
            panic!("expected authentication")
        };
        let handoff = fixture
            .flows()
            .resume(
                &fixture.access(),
                FLOW,
                &reference,
                &bearer,
                |_, actual, effect| actual == &intent && effect == wanted,
            )
            .await
            .unwrap();
        assert_eq!((handoff.intent, handoff.effect), (intent, wanted));
        assert_eq!(
            fixture
                .store
                .try_read_committed()
                .unwrap()
                .identity
                .dispositions
                .len(),
            1
        );
    }
}
