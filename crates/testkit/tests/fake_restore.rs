use std::{
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
};

use admin::{
    domain::settings::{SettingKey, SettingValue},
    ports::settings_repository::{SettingVersion, SettingsRepository},
};
use identity::{
    application::{
        request_deletion::{Confirmation, Disclosure, DisclosureQuote, RequestDeletion},
        request_otp::{SendRequest, SendResult},
        services::IdentityServices,
        verify_otp::{VerifyInput, VerifyResult},
    },
    domain::{
        origin::{AccountSection, Intent, Origin, PriorSelection},
        otp::OtpPolicy,
    },
    ports::{
        AccountState, Bearer, BindingDigest, ChallengeState, FrozenDeletion, OperationKey,
        OtpBinding, RatePolicy, SignedOrigin, SubmissionOutcome, Tokens,
    },
};
use kernel::{
    ids::{AccountId, UserChallengeId},
    ports::unit_of_work::TransactionMode,
};
use testkit::fakes::{
    clock::FixedClock,
    id_generator::SequenceIdGenerator,
    identity::{
        FakeAccountRepository, FakeAnalyticsRepository, FakeIdentityAuditRepository,
        FakeIdentityCrypto, FakeIdentitySmsSender, FakeOriginRepository, FakeOtpRepository,
        FakeRateLimiter, FakeSessionRepository, IdentityState, IdentityWrite,
    },
    settings_repository::FakeSettingsRepository,
    store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const PHONE: &str = "09120001007";
const NETWORK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

struct Fixture {
    store: FakeStore,
    clock: Arc<FixedClock>,
    sms: Arc<FakeIdentitySmsSender>,
    identity: IdentityServices,
    settings: FakeSettingsRepository,
}

struct Proof {
    origin: SignedOrigin,
    browser: BindingDigest,
    challenge: UserChallengeId,
    code: [u8; 6],
}

impl Fixture {
    async fn new() -> Self {
        let store = FakeStore::new();
        let clock = Arc::new(FixedClock::new(NOW));
        let sms = Arc::new(FakeIdentitySmsSender::scripted(
            [SubmissionOutcome::Accepted; 8],
        ));
        let limits = RatePolicy {
            phone_limit: 12.try_into().unwrap(),
            network_limit: 12.try_into().unwrap(),
            window: Duration::minutes(5),
        };
        let identity = IdentityServices {
            uow: Arc::new(FakeUnitOfWork::new(store.clone())),
            accounts: Arc::new(FakeAccountRepository::new(store.clone())),
            otps: Arc::new(FakeOtpRepository::new(store.clone())),
            sessions: Arc::new(FakeSessionRepository::new(store.clone())),
            origins: Arc::new(FakeOriginRepository::new(store.clone())),
            rates: Arc::new(FakeRateLimiter::new(store.clone())),
            clock: clock.clone(),
            ids: Arc::new(SequenceIdGenerator::new(70)),
            crypto: Arc::new(FakeIdentityCrypto::default()),
            audit: Arc::new(FakeIdentityAuditRepository::new(store.clone())),
            analytics: Arc::new(FakeAnalyticsRepository::new(store.clone())),
            primary: sms.clone(),
            secondary: sms.clone(),
            otp_policy: OtpPolicy::new(
                Duration::minutes(2),
                Duration::SECOND,
                3.try_into().unwrap(),
                limits,
                limits,
            )
            .unwrap(),
            session_lifetime: Duration::days(40),
            origin_lifetime: Duration::minutes(5),
            proof_lifetime: Duration::minutes(10),
            approval_lifetime: Duration::hours(24),
        };
        let settings = FakeSettingsRepository::new(store.clone());
        let mut tx = identity
            .uow
            .begin(TransactionMode::ReadWrite)
            .await
            .unwrap();
        settings
            .seed(
                &mut tx,
                vec![
                    SettingVersion::new(
                        "019a53a0-0000-7000-8000-000000000030".parse().unwrap(),
                        SettingKey::AccountRecoveryDays,
                        SettingValue::Number(30),
                        "019a53a0-0000-7000-8000-000000000031".parse().unwrap(),
                        NOW,
                    )
                    .unwrap(),
                ],
            )
            .await
            .unwrap();
        identity.uow.commit(tx).await.unwrap();
        Self {
            store,
            clock,
            sms,
            identity,
            settings,
        }
    }

    fn state(&self) -> IdentityState {
        self.store.try_read_committed().unwrap().identity
    }

    async fn issue(&self, flow: u8) -> Proof {
        let browser = BindingDigest::new([flow; 32]);
        let origin = self
            .identity
            .origins()
            .capture(
                browser,
                &Origin::new(
                    PriorSelection::SafeExit,
                    Intent::Account(AccountSection::Account),
                ),
                self.identity.origin_lifetime,
            )
            .await
            .unwrap();
        let SendResult::Challenge { id: challenge, .. } = self
            .identity
            .request_otp()
            .execute(SendRequest {
                phone: PHONE,
                browser,
                operation: OperationKey::new([flow; 32]),
                network: NETWORK,
            })
            .await
            .unwrap()
        else {
            panic!("expected challenge")
        };
        let messages = self.sms.captured();
        let message = messages.last().unwrap();
        assert_eq!(message.challenge, challenge);
        Proof {
            origin,
            browser,
            challenge,
            code: *message.code.expose(),
        }
    }

    async fn verify(
        &self,
        proof: &Proof,
        guess: Option<&str>,
        key: u8,
    ) -> Result<VerifyResult, kernel::error::DomainError> {
        self.identity
            .verify_otp()
            .execute(VerifyInput {
                phone: PHONE,
                code: guess.unwrap_or_else(|| std::str::from_utf8(&proof.code).unwrap()),
                browser: proof.browser,
                network: NETWORK,
                challenge: proof.challenge,
                operation: OperationKey::new([key; 32]),
                origin: &proof.origin,
            })
            .await
    }

    async fn sign_in(&self, flow: u8) -> (AccountId, Bearer) {
        let proof = self.issue(flow).await;
        let VerifyResult::Authenticated {
            account, bearer, ..
        } = self.verify(&proof, None, flow + 64).await.unwrap()
        else {
            panic!("expected authenticated session from captured code")
        };
        self.clock.advance(Duration::SECOND);
        (account, bearer)
    }

    async fn freeze(&self, account: AccountId, bearer: &Bearer) -> FrozenDeletion {
        let deletion = RequestDeletion {
            access: self.identity.access(),
            settings: &self.settings,
            otps: &*self.identity.otps,
            analytics: &*self.identity.analytics,
            ids: &*self.identity.ids,
            review_lifetime: Duration::minutes(2),
        };
        let quote = DisclosureQuote {
            account,
            amount: Tokens(120),
            decision: OperationKey::new([120; 32]),
        };
        let Disclosure::Reviewed(terms) = deletion.review(bearer, Some(quote)).await.unwrap()
        else {
            panic!("expected fixture disclosure")
        };
        let Confirmation::Confirmed(request) = deletion
            .confirm(
                bearer,
                &terms,
                Some(quote),
                OperationKey::new([121; 32]),
                true,
            )
            .await
            .unwrap()
        else {
            panic!("expected pending state")
        };
        request
    }

    fn assert_pending(&self, request: &FrozenDeletion, session_count: usize) {
        let state = self.state();
        assert_eq!(state.pending[&request.id], *request);
        assert_eq!(
            state.accounts[&request.account].state,
            AccountState::PendingDeletion(request.id)
        );
        assert_eq!(state.sessions.len(), session_count);
        assert!(
            state
                .sessions
                .values()
                .all(|session| session.revoked_at.is_some())
        );
    }
}

#[tokio::test]
async fn unused_preconfirmation_otp_cannot_restore_but_fresh_pending_otp_can() {
    let f = Fixture::new().await;
    let (account, cookie) = f.sign_in(1).await;
    let early = f.issue(2).await;
    let saved = f.state().challenges[&early.challenge].clone();
    assert_eq!(saved.state, ChallengeState::Pending);
    assert_eq!(saved.binding, OtpBinding::SignIn);
    let request = f.freeze(account, &cookie).await;
    assert!(request.accepted_at < saved.expires_at);
    assert!(matches!(
        f.verify(&early, None, 75).await.unwrap(),
        VerifyResult::InvalidProof
    ));
    f.assert_pending(&request, 1);
    f.clock.advance(Duration::SECOND);
    let fresh = f.issue(3).await;
    assert_eq!(
        f.state().challenges[&fresh.challenge].binding,
        OtpBinding::PendingRestore(request.id)
    );
    assert!(
        matches!(f.verify(&fresh, None, 76).await.unwrap(), VerifyResult::Authenticated { account: restored, .. } if restored == account)
    );
    assert!(f.state().pending.is_empty());
}

#[tokio::test]
async fn wrong_cancelled_or_requested_sms_leaves_deadline_unchanged() {
    let f = Fixture::new().await;
    let (account, cookie) = f.sign_in(1).await;
    let request = f.freeze(account, &cookie).await;
    let issued = f.issue(2).await;
    f.assert_pending(&request, 1);
    let wrong = if &issued.code == b"000000" {
        "111111"
    } else {
        "000000"
    };
    assert!(matches!(
        f.verify(&issued, Some(wrong), 76).await.unwrap(),
        VerifyResult::WrongCode
    ));
    f.assert_pending(&request, 1);
    f.identity
        .origins()
        .cancel(issued.browser, &issued.origin)
        .await
        .unwrap();
    assert!(f.verify(&issued, None, 77).await.is_err());
    f.assert_pending(&request, 1);
    assert_eq!(
        f.state().challenges[&issued.challenge].state,
        ChallengeState::Pending
    );
}

#[tokio::test]
async fn day29_restore_only_verifying_browser_and_predeletion_cookie_stays_denied() {
    let f = Fixture::new().await;
    let (account, a) = f.sign_in(1).await;
    let (same, b) = f.sign_in(2).await;
    assert_eq!(account, same);
    let original = f
        .identity
        .access()
        .execute(Some(&b))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        f.identity.access().execute(Some(&a)).await.unwrap(),
        Some(original)
    );
    let b_digest = f.identity.crypto.digest_bearer(&b).await.unwrap();
    let old_b = f
        .state()
        .sessions
        .values()
        .find(|session| session.digest == b_digest)
        .unwrap()
        .clone();
    let request = f.freeze(account, &a).await;
    f.clock.advance(Duration::days(29));
    assert!(request.deadline - Duration::days(1) < old_b.expires_at);
    let proof_a = f.issue(3).await;
    let VerifyResult::Authenticated {
        account: restored,
        bearer: fresh_a,
        ..
    } = f.verify(&proof_a, None, 71).await.unwrap()
    else {
        panic!("fresh pending-lifecycle proof did not restore")
    };
    assert_eq!(restored, account);
    assert!(
        f.identity
            .access()
            .execute(Some(&b))
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        f.identity
            .access()
            .execute(Some(&a))
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        f.identity.access().execute(Some(&fresh_a)).await.unwrap(),
        Some(original)
    );
    let (same, fresh_b) = f.sign_in(4).await;
    assert_eq!(same, account);
    assert_eq!(
        f.identity.access().execute(Some(&fresh_b)).await.unwrap(),
        Some(original)
    );
    assert_eq!(
        f.identity.access().execute(Some(&fresh_a)).await.unwrap(),
        Some(original)
    );
}

#[tokio::test]
async fn failed_session_insert_rolls_back_restore_and_proof_consumption() {
    let f = Fixture::new().await;
    let (account, cookie) = f.sign_in(1).await;
    let request = f.freeze(account, &cookie).await;
    let proof = f.issue(2).await;
    f.store.fail_identity_write(IdentityWrite::InsertSession);
    assert!(f.verify(&proof, None, 72).await.is_err());
    f.assert_pending(&request, 1);
    assert_eq!(
        f.state().challenges[&proof.challenge].state,
        ChallengeState::Pending
    );
    assert!(
        matches!(f.verify(&proof, None, 72).await.unwrap(), VerifyResult::Authenticated { account: restored, .. } if restored == account)
    );
}
