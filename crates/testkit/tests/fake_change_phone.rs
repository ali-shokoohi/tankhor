//! T068: stateful driver for ordinary phone change on one shared `FakeStore`.
//! The service module `identity::application::change_phone` and `RequestOtp::execute_change`
//! do not exist until T069, so this driver is a registered intended compile-only RED.
use std::net::{IpAddr, Ipv4Addr};

use identity::{
    application::{
        change_phone::{ChangeInput, ChangeOutcome, ChangePhone},
        request_otp::{ChangeSendRequest, RequestOtp, SendRequest, SendResult, SendStep},
        verify_change_otp::{ChangeVerifyInput, ChangeVerifyResult, VerifyChangeOtp},
        verify_otp::{VerifyInput, VerifyOtp, VerifyResult},
    },
    domain::{
        origin::{AccountSection, Intent, Origin, PriorSelection},
        otp::OtpPolicy,
        phone::normalize_phone,
    },
    ports::{
        AccountRecord, Bearer, BindingDigest, ChangeProof, ChangeProofId, ChangeScope,
        IdentityCrypto, OperationKey, OriginClaims, OriginRecord, OriginRepository, OtpBinding,
        PhoneDigest, Preferences, RatePolicy, SubmissionOutcome,
    },
};
use kernel::{
    ids::{AccountId, UserChallengeId},
    locale::{Locale, Theme},
    ports::unit_of_work::{TransactionMode, UnitOfWork},
};
use testkit::fakes::{
    clock::FixedClock,
    id_generator::SequenceIdGenerator,
    identity::{
        FakeAccountRepository, FakeAnalyticsRepository, FakeIdentityCrypto, FakeIdentitySmsSender,
        FakeOriginRepository, FakeOtpRepository, FakeRateLimiter, FakeSessionRepository,
        IdentityState,
    },
    store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const TTL: Duration = Duration::minutes(2);
const PHONE_OLD: &str = "09120001001";
const PHONE_NEW: &str = "09120009999";
const PHONE_TAKEN: &str = "09120002002";
const PHONE_OTHER: &str = "09120007777";
const NET_A: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const BROWSER_A: BindingDigest = BindingDigest::new([1; 32]);
const BROWSER_B: BindingDigest = BindingDigest::new([2; 32]);
const FLOW: OperationKey = OperationKey::new([30; 32]);

fn limits(phone_limit: u32, network_limit: u32) -> RatePolicy {
    RatePolicy {
        phone_limit: phone_limit.try_into().unwrap(),
        network_limit: network_limit.try_into().unwrap(),
        window: Duration::minutes(4),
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
            sms: FakeIdentitySmsSender::scripted([SubmissionOutcome::Accepted; 16]),
            store,
        }
    }

    fn committed(&self) -> IdentityState {
        self.store.try_read_committed().unwrap().identity
    }

    fn record(&self, account: AccountId) -> AccountRecord {
        self.committed().accounts.get(&account).unwrap().clone()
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

    fn change_verify(&self) -> VerifyChangeOtp<'_> {
        VerifyChangeOtp {
            uow: &self.uow,
            otps: &self.otps,
            rates: &self.rates,
            clock: &self.clock,
            crypto: &self.crypto,
            rate: limits(8, 8),
            proof_lifetime: Duration::minutes(10),
        }
    }

    fn change_phone(&self) -> ChangePhone<'_> {
        ChangePhone {
            uow: &self.uow,
            accounts: &self.accounts,
            sessions: &self.sessions,
            otps: &self.otps,
            clock: &self.clock,
            crypto: &self.crypto,
        }
    }

    async fn digest_of(&self, phone: &str) -> PhoneDigest {
        self.crypto
            .lookup_digest(&normalize_phone(phone).unwrap())
            .await
            .unwrap()
    }

    /// Sign one browser in for `phone`, returning its account and live bearer.
    async fn bootstrap(
        &self,
        phone: &str,
        browser: BindingDigest,
        seed: u8,
    ) -> (AccountId, Bearer) {
        let origin_key = OperationKey::new([80 + seed; 32]);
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
        let sent = self
            .request()
            .execute(SendRequest {
                phone,
                browser,
                operation: OperationKey::new([seed * 4 + 1; 32]),
                network: NET_A,
            })
            .await
            .unwrap();
        let SendResult::Challenge { id: challenge, .. } = sent else {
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
        let verified = verify
            .execute(VerifyInput {
                phone,
                code: std::str::from_utf8(&digits).unwrap(),
                browser,
                network: NET_A,
                challenge,
                operation: OperationKey::new([seed * 4 + 2; 32]),
                origin: &origin,
            })
            .await
            .unwrap();
        let VerifyResult::Authenticated { bearer, .. } = verified else {
            panic!("expected a successful sign-in")
        };
        let digest = self.digest_of(phone).await;
        let account = self
            .committed()
            .accounts
            .values()
            .find(|record| record.phone.digest == digest)
            .expect("bootstrap account")
            .id;
        (account, bearer)
    }

    /// Issue a change-purpose challenge through the deferred purpose-aware path and verify
    /// the captured digits, returning the bound proof, its challenge and the code.
    async fn issue_proof(
        &self,
        phone: &str,
        browser: BindingDigest,
        binding: OtpBinding,
        operation: OperationKey,
    ) -> (ChangeProofId, UserChallengeId, [u8; 6]) {
        let sent = self
            .request()
            .execute_change(ChangeSendRequest {
                phone,
                browser,
                operation,
                network: NET_A,
                binding,
            })
            .await
            .unwrap();
        let SendResult::Challenge {
            id: challenge,
            step: SendStep::EnterCode,
            ..
        } = sent
        else {
            panic!("expected an entered-code challenge, got {sent:?}")
        };
        let digits = *self.sms.captured().last().unwrap().code.expose();
        let verified = self
            .change_verify()
            .execute(ChangeVerifyInput {
                phone,
                code: std::str::from_utf8(&digits).unwrap(),
                browser,
                network: NET_A,
                challenge,
            })
            .await
            .unwrap();
        let ChangeVerifyResult::Recorded { proof, .. } = verified else {
            panic!("expected a bound proof")
        };
        (proof, challenge, digits)
    }

    async fn ordinary_pair(
        &self,
        scope: ChangeScope,
        op_old: u8,
        op_new: u8,
    ) -> (
        ChangeProofId,
        UserChallengeId,
        ChangeProofId,
        UserChallengeId,
        [u8; 6],
    ) {
        let (old_proof, old_challenge, old_digits) = self
            .issue_proof(
                PHONE_OLD,
                BROWSER_A,
                OtpBinding::OldPhone(scope),
                OperationKey::new([op_old; 32]),
            )
            .await;
        let (new_proof, new_challenge, _) = self
            .issue_proof(
                PHONE_NEW,
                BROWSER_A,
                OtpBinding::NewPhone(scope),
                OperationKey::new([op_new; 32]),
            )
            .await;
        (
            old_proof,
            old_challenge,
            new_proof,
            new_challenge,
            old_digits,
        )
    }

    fn live_proofs(&self) -> Vec<ChangeProof> {
        self.committed()
            .proofs
            .values()
            .filter(|proof| proof.consumed_at.is_none())
            .copied()
            .collect()
    }
}

#[tokio::test]
async fn ordinary_change_consumes_both_fresh_proofs_on_same_account() {
    let f = Fixture::new();
    let (account, bearer) = f.bootstrap(PHONE_OLD, BROWSER_A, 1).await;
    let before = f.record(account);
    let scope = ChangeScope {
        account,
        phone_version: before.phone_version,
        phone: before.phone.digest,
        flow: FLOW,
    };
    let (old_proof, old_challenge, new_proof, new_challenge, old_digits) =
        f.ordinary_pair(scope, 31, 32).await;
    let outcome = f
        .change_phone()
        .execute(ChangeInput {
            bearer: &bearer,
            expected_phone_version: before.phone_version,
            old_proof,
            old_challenge,
            new_proof,
            new_challenge,
            replacement: PHONE_NEW,
        })
        .await
        .unwrap();
    assert_eq!(outcome, ChangeOutcome::Changed { account });
    let after = f.record(account);
    let proved = f.digest_of(PHONE_NEW).await;
    assert_eq!(after.id, account);
    assert_eq!(after.phone.digest, proved);
    assert_eq!(after.phone_version, before.phone_version + 1);
    assert_eq!(after.generation, before.generation);
    assert_eq!(
        after.preferences,
        Preferences {
            locale: Locale::Fa,
            theme: Theme::System
        }
    );
    // Both proofs are consumed exactly once; no new account or session appeared, so the
    // same bearer keeps authorising and other devices (their own sessions) are untouched:
    // the account — not the phone — remains the identity every later job keys on.
    assert_eq!(f.live_proofs().len(), 0);
    assert_eq!(
        f.committed()
            .proofs
            .values()
            .filter(|proof| proof.consumed_at.is_some())
            .count(),
        2
    );
    let sessions_before: Vec<_> = f.committed().sessions.keys().copied().collect();
    // Replay of the consumed pair changes nothing further.
    let outcome = f
        .change_phone()
        .execute(ChangeInput {
            bearer: &bearer,
            expected_phone_version: before.phone_version,
            old_proof,
            old_challenge,
            new_proof,
            new_challenge,
            replacement: PHONE_NEW,
        })
        .await
        .unwrap();
    assert_eq!(outcome, ChangeOutcome::InvalidProof);
    let replayed = f.record(account);
    assert_eq!(replayed.phone_version, after.phone_version);
    assert_eq!(replayed.phone.digest, after.phone.digest);
    let sessions_after: Vec<_> = f.committed().sessions.keys().copied().collect();
    assert_eq!(sessions_before, sessions_after);
    assert_eq!(f.committed().accounts.len(), 1);
    // The consumed challenges cannot re-issue proofs.
    let reverify = f
        .change_verify()
        .execute(ChangeVerifyInput {
            phone: PHONE_OLD,
            code: std::str::from_utf8(&old_digits).unwrap(),
            browser: BROWSER_A,
            network: NET_A,
            challenge: old_challenge,
        })
        .await
        .unwrap();
    assert_eq!(reverify, ChangeVerifyResult::InvalidProof);
    assert_eq!(f.live_proofs().len(), 0);
}

#[tokio::test]
async fn sign_in_grants_no_proof_and_taken_number_conflicts_unchanged() {
    let f = Fixture::new();
    // Sign-in creates a session, never a change proof: trying to rebind with absent
    // proof ids refuses without touching the number.
    let (account, bearer) = f.bootstrap(PHONE_OLD, BROWSER_A, 1).await;
    let before = f.record(account);
    assert!(f.committed().proofs.is_empty());
    let outcome = f
        .change_phone()
        .execute(ChangeInput {
            bearer: &bearer,
            expected_phone_version: before.phone_version,
            old_proof: ChangeProofId::new([77; 32]),
            old_challenge: "019a53a0-0000-7000-8000-000000000071".parse().unwrap(),
            new_proof: ChangeProofId::new([78; 32]),
            new_challenge: "019a53a0-0000-7000-8000-000000000072".parse().unwrap(),
            replacement: PHONE_NEW,
        })
        .await
        .unwrap();
    assert_eq!(outcome, ChangeOutcome::InvalidProof);
    assert_eq!(f.record(account).phone.digest, before.phone.digest);

    // A second live account holds PHONE_TAKEN; changing into it conflicts and leaves
    // both accounts and all issued proofs untouched.
    let (other, _other_bearer) = f.bootstrap(PHONE_TAKEN, BROWSER_B, 2).await;
    let other_before = f.record(other);
    let scope = ChangeScope {
        account,
        phone_version: before.phone_version,
        phone: before.phone.digest,
        flow: FLOW,
    };
    let (old_proof, old_challenge, _) = f
        .issue_proof(
            PHONE_OLD,
            BROWSER_A,
            OtpBinding::OldPhone(scope),
            OperationKey::new([33; 32]),
        )
        .await;
    let (new_proof, new_challenge, _) = f
        .issue_proof(
            PHONE_TAKEN,
            BROWSER_A,
            OtpBinding::NewPhone(scope),
            OperationKey::new([34; 32]),
        )
        .await;
    let outcome = f
        .change_phone()
        .execute(ChangeInput {
            bearer: &bearer,
            expected_phone_version: before.phone_version,
            old_proof,
            old_challenge,
            new_proof,
            new_challenge,
            replacement: PHONE_TAKEN,
        })
        .await
        .unwrap();
    assert_eq!(outcome, ChangeOutcome::Conflict);
    assert_eq!(f.record(account).phone.digest, before.phone.digest);
    assert_eq!(f.record(account).phone_version, before.phone_version);
    assert_eq!(f.record(other).phone.digest, other_before.phone.digest);
    assert_eq!(f.record(other).phone_version, other_before.phone_version);
    assert_eq!(f.live_proofs().len(), 2);
    assert_eq!(f.committed().accounts.len(), 2);
    assert_eq!(f.digest_of(PHONE_TAKEN).await, other_before.phone.digest);
}

#[tokio::test]
async fn reused_or_expired_or_mismatched_proof_leaves_number_unchanged() {
    let f = Fixture::new();
    let (account, bearer) = f.bootstrap(PHONE_OLD, BROWSER_A, 1).await;
    let before = f.record(account);
    let scope = ChangeScope {
        account,
        phone_version: before.phone_version,
        phone: before.phone.digest,
        flow: FLOW,
    };

    // Expired proofs refuse and change nothing.
    let (old_proof, old_challenge, new_proof, new_challenge, _) =
        f.ordinary_pair(scope, 35, 36).await;
    f.clock.advance(Duration::minutes(11));
    let outcome = f
        .change_phone()
        .execute(ChangeInput {
            bearer: &bearer,
            expected_phone_version: before.phone_version,
            old_proof,
            old_challenge,
            new_proof,
            new_challenge,
            replacement: PHONE_NEW,
        })
        .await
        .unwrap();
    assert_eq!(outcome, ChangeOutcome::InvalidProof);
    assert_eq!(f.record(account).phone.digest, before.phone.digest);
    assert_eq!(f.record(account).phone_version, before.phone_version);

    // Stale expected phone version conflicts and changes nothing.
    let (old_proof, old_challenge, new_proof, new_challenge, _) =
        f.ordinary_pair(scope, 37, 38).await;
    let outcome = f
        .change_phone()
        .execute(ChangeInput {
            bearer: &bearer,
            expected_phone_version: before.phone_version + 5,
            old_proof,
            old_challenge,
            new_proof,
            new_challenge,
            replacement: PHONE_NEW,
        })
        .await
        .unwrap();
    assert_eq!(outcome, ChangeOutcome::Conflict);
    assert_eq!(f.record(account).phone.digest, before.phone.digest);

    // A proof verified for one number can never write a different number.
    f.clock.advance(Duration::seconds(2));
    let (old_proof, old_challenge, new_proof, new_challenge, _) =
        f.ordinary_pair(scope, 39, 40).await;
    let outcome = f
        .change_phone()
        .execute(ChangeInput {
            bearer: &bearer,
            expected_phone_version: before.phone_version,
            old_proof,
            old_challenge,
            new_proof,
            new_challenge,
            replacement: PHONE_OTHER,
        })
        .await
        .unwrap();
    assert_eq!(outcome, ChangeOutcome::InvalidProof);
    assert_eq!(f.record(account).phone.digest, before.phone.digest);

    // Fresh correct proofs succeed once; immediate reuse refuses and the version moves
    // exactly one step.
    f.clock.advance(Duration::seconds(2));
    let (old_proof, old_challenge, new_proof, new_challenge, _) =
        f.ordinary_pair(scope, 41, 42).await;
    let outcome = f
        .change_phone()
        .execute(ChangeInput {
            bearer: &bearer,
            expected_phone_version: before.phone_version,
            old_proof,
            old_challenge,
            new_proof,
            new_challenge,
            replacement: PHONE_NEW,
        })
        .await
        .unwrap();
    assert_eq!(outcome, ChangeOutcome::Changed { account });
    let changed = f.record(account);
    assert_eq!(changed.phone.digest, f.digest_of(PHONE_NEW).await);
    assert_eq!(changed.phone_version, before.phone_version + 1);
    let outcome = f
        .change_phone()
        .execute(ChangeInput {
            bearer: &bearer,
            expected_phone_version: before.phone_version,
            old_proof,
            old_challenge,
            new_proof,
            new_challenge,
            replacement: PHONE_NEW,
        })
        .await
        .unwrap();
    assert_eq!(outcome, ChangeOutcome::InvalidProof);
    assert_eq!(f.record(account).phone_version, changed.phone_version);
    assert_eq!(f.committed().accounts.len(), 1);
}
