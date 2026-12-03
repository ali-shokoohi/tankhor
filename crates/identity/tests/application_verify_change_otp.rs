//! Direct mock driver for the change-proof verifier: it must charge, check, consume and
//! persist one bound proof in order, and must never resolve an account, restore, issue a
//! bearer or take an origin. A sign-in challenge yields no change proof.

use std::net::{IpAddr, Ipv4Addr};

use identity::{
    application::verify_change_otp::{ChangeVerifyInput, ChangeVerifyResult, VerifyChangeOtp},
    ports::{
        BindingDigest, ChallengeRecord, ChallengeState, ChangeProof, ChangeProofId, ChangeScope,
        MockIdentityCrypto, MockOtpRepository, MockRateLimiter, NetworkRateKey, OperationKey,
        OtpBinding, OtpDigest, PhoneDigest, PhoneRateKey, RateDecision, RatePolicy, RatePurpose,
    },
};
use kernel::{
    error::DomainError,
    ids::{AccountId, UserChallengeId},
    ports::{
        clock::MockClock,
        unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
    },
};
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const PROOF_LIFETIME: Duration = Duration::minutes(10);
const BROWSER: BindingDigest = BindingDigest::new([1; 32]);
const PHONE: PhoneDigest = PhoneDigest::new([2; 32]);
const PHONE_RATE: PhoneRateKey = PhoneRateKey::new([3; 32]);
const NETWORK_RATE: NetworkRateKey = NetworkRateKey::new([4; 32]);
const FLOW: OperationKey = OperationKey::new([5; 32]);
const CASE: OperationKey = OperationKey::new([6; 32]);
const ATTEMPT: OperationKey = OperationKey::new([11; 32]);
const DIGEST: OtpDigest = OtpDigest::new([8; 32]);
const PROOF_ID: ChangeProofId = ChangeProofId::new([8; 32]);
const PHONE_INPUT: &str = "09120001234";
const CODE: &str = "012345";

#[derive(Clone, Copy, Debug)]
enum Case {
    OldPhone,
    NewPhone,
    Reviewed,
    SignInRejected,
    WrongCode,
}

fn scope() -> ChangeScope {
    ChangeScope {
        account: "019a53a0-0000-7000-8000-000000000012"
            .parse::<AccountId>()
            .unwrap(),
        phone_version: 3,
        phone: PHONE,
        flow: FLOW,
    }
}

fn binding(case: Case) -> OtpBinding {
    match case {
        Case::OldPhone => OtpBinding::OldPhone(scope()),
        Case::NewPhone => OtpBinding::NewPhone(scope()),
        Case::Reviewed => OtpBinding::ReviewedReplacement {
            case: CASE,
            scope: scope(),
        },
        Case::SignInRejected | Case::WrongCode => OtpBinding::SignIn,
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one ordered transaction across three ports with a forbidden-call guard"
)]
async fn scenario(case: Case) -> Result<ChangeVerifyResult, DomainError> {
    let challenge: UserChallengeId = "019a53a0-0000-7000-8000-000000000011".parse().unwrap();
    // A wrong-code case keeps the change purpose; only the sign-in case rejects by purpose.
    let record_binding = match case {
        Case::WrongCode => OtpBinding::OldPhone(scope()),
        other => binding(other),
    };
    let mut seq = mockall::Sequence::new();
    let mut uow = MockUnitOfWork::new();
    let mut otps = MockOtpRepository::new();
    let mut rates = MockRateLimiter::new();
    let mut clock = MockClock::new();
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
    // The one port that could mint authority must never be touched by a change verifier.
    crypto.expect_issue_bearer().never();
    crypto.expect_digest_bearer().never();
    crypto.expect_protect_phone().never();
    crypto.expect_verify_origin().never();
    crypto.expect_sign_origin().never();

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
                browser: BROWSER,
                binding: record_binding,
                digest: DIGEST,
                expires_at: NOW + Duration::minutes(2),
                resend_at: NOW,
                attempts_left: if matches!(case, Case::WrongCode) {
                    2
                } else {
                    3
                },
                state: ChallengeState::Pending,
                operation: ATTEMPT,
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
            charge.subject == PHONE
                && charge.phone == PHONE_RATE
                && charge.network == NETWORK_RATE
                && charge.now == NOW
                && charge.purpose == RatePurpose::Verify
        })
        .once()
        .in_sequence(&mut seq)
        .return_const(Ok(RateDecision::Allowed));

    // A sign-in challenge is refused on purpose before the code is ever compared.
    if matches!(case, Case::SignInRejected) {
        uow.expect_commit()
            .once()
            .in_sequence(&mut seq)
            .return_const(Ok(()));
    } else {
        let matches = !matches!(case, Case::WrongCode);
        crypto
            .expect_verify_otp()
            .withf(move |id, purpose, code, digest| {
                *id == challenge
                    && *purpose == record_binding
                    && code.expose() == CODE.as_bytes()
                    && *digest == DIGEST
            })
            .once()
            .in_sequence(&mut seq)
            .return_const(Ok(matches));
        if matches!(case, Case::WrongCode) {
            otps.expect_record_guess()
                .withf(move |_, id, operation, now| {
                    *id == challenge && *operation == ATTEMPT && *now == NOW
                })
                .once()
                .in_sequence(&mut seq)
                .return_const(Ok(()));
        }
        if matches {
            otps.expect_consume_challenge()
                .withf(move |_, id, browser, purpose, now| {
                    *id == challenge
                        && *browser == BROWSER
                        && *purpose == record_binding
                        && *now == NOW
                })
                .once()
                .in_sequence(&mut seq)
                .return_const(Ok(()));
            // Exactly one fresh, unused proof bound to the consumed challenge digest,
            // its role/case/scope and expiry — the named witness.
            otps.expect_put_change_proof()
                .withf(move |_, proof: &ChangeProof| {
                    proof.id == PROOF_ID
                        && proof.binding == record_binding
                        && proof.expires_at == NOW + PROOF_LIFETIME
                        && proof.consumed_at.is_none()
                })
                .once()
                .in_sequence(&mut seq)
                .return_const(Ok(()));
        }
        uow.expect_commit()
            .once()
            .in_sequence(&mut seq)
            .return_const(Ok(()));
    }

    VerifyChangeOtp {
        uow: &uow,
        otps: &otps,
        rates: &rates,
        clock: &clock,
        crypto: &crypto,
        rate: RatePolicy {
            phone_limit: 4.try_into().unwrap(),
            network_limit: 9.try_into().unwrap(),
            window: Duration::minutes(4),
        },
        proof_lifetime: PROOF_LIFETIME,
    }
    .execute(ChangeVerifyInput {
        phone: PHONE_INPUT,
        code: CODE,
        browser: BROWSER,
        network: IpAddr::V4(Ipv4Addr::LOCALHOST),
        challenge,
    })
    .await
}

#[tokio::test]
async fn verify_change_otp_records_bound_proof_only() {
    for case in [Case::OldPhone, Case::NewPhone, Case::Reviewed] {
        let ChangeVerifyResult::Recorded {
            proof,
            binding: recorded,
        } = scenario(case).await.unwrap()
        else {
            panic!("expected a recorded proof for {case:?}");
        };
        assert_eq!(proof, PROOF_ID);
        assert_eq!(recorded, binding(case));
    }
}

#[tokio::test]
async fn sign_in_challenge_records_no_change_proof() {
    assert!(matches!(
        scenario(Case::SignInRejected).await.unwrap(),
        ChangeVerifyResult::InvalidProof
    ));
}

#[tokio::test]
async fn wrong_code_commits_guess_and_records_no_proof() {
    assert!(matches!(
        scenario(Case::WrongCode).await.unwrap(),
        ChangeVerifyResult::WrongCode
    ));
}
