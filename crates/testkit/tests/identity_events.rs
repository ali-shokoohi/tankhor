//! T080: PRD §13 redacted events must mirror committed outcomes exactly once.
//!
//! Drives the auth funnel and the deletion lifecycle through the shared fakes with a
//! recording analytics repository attached, then requires one bounded event per
//! committed fact: prompt/sent/failed/completed/cancelled, deletion requested and
//! restored; no success event for wrong-code, refused or rolled-back paths; no
//! duplicate on idempotent replay; no final product event while owner dispositions
//! are absent (the 002 sweep records identity erasure through the audit only); and
//! no phone, code, network or bearer material in any event payload.

use std::{
    net::{IpAddr, Ipv4Addr},
    num::NonZeroU32,
    sync::Arc,
};

use admin::{
    domain::settings::{SettingKey, SettingValue},
    ports::settings_repository::{SettingVersion, SettingsRepository},
};
use identity::{
    application::{
        finalise_deletion::FinaliseDeletion,
        request_deletion::{Confirmation, Disclosure, DisclosureQuote, RequestDeletion},
        request_otp::{SendRequest, SendResult},
        services::IdentityServices,
        verify_otp::{VerifyInput, VerifyResult},
    },
    domain::{
        origin::{AccountSection, Intent, ItemRef, Origin, PriorSelection, TryOnTarget},
        otp::OtpPolicy,
    },
    ports::{
        AnalyticsEvent, AuthFailure, Bearer, BindingDigest, FrozenDeletion, OperationKey,
        OriginCategory, ProviderSlot, RatePolicy, SignedOrigin, SubmissionOutcome, Tokens,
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
const PHONE: &str = "09120001101";
const OTHER: &str = "09120001102";
const NETWORK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

struct Proof {
    origin: SignedOrigin,
    browser: BindingDigest,
    challenge: UserChallengeId,
    code: [u8; 6],
}

struct Fixture {
    store: FakeStore,
    clock: Arc<FixedClock>,
    sms: Arc<FakeIdentitySmsSender>,
    identity: IdentityServices,
    settings: FakeSettingsRepository,
}

impl Fixture {
    async fn new(script: [SubmissionOutcome; 6]) -> Self {
        let store = FakeStore::new();
        let clock = Arc::new(FixedClock::new(NOW));
        let sms = Arc::new(FakeIdentitySmsSender::scripted(script));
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
            ids: Arc::new(SequenceIdGenerator::new(90)),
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
                        "019a53a0-0000-7000-8000-000000000090".parse().unwrap(),
                        SettingKey::AccountRecoveryDays,
                        SettingValue::Number(30),
                        "019a53a0-0000-7000-8000-000000000091".parse().unwrap(),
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

    fn events(&self) -> Vec<AnalyticsEvent> {
        self.state().analytics.values().cloned().collect()
    }

    fn count(&self, wanted: &AnalyticsEvent) -> usize {
        self.state()
            .analytics
            .values()
            .filter(|event| *event == wanted)
            .count()
    }

    async fn capture(&self, browser: u8, intent: Intent) -> SignedOrigin {
        self.identity
            .origins()
            .capture(
                BindingDigest::new([browser; 32]),
                &Origin::new(PriorSelection::SafeExit, intent),
                self.identity.origin_lifetime,
            )
            .await
            .unwrap()
    }

    async fn issue(&self, phone: &str, flow: u8, send_op: u8) -> Proof {
        let browser = BindingDigest::new([flow; 32]);
        let origin = self
            .capture(flow, Intent::Account(AccountSection::Account))
            .await;
        let SendResult::Challenge { id, .. } = self
            .identity
            .request_otp()
            .execute(SendRequest {
                phone,
                browser,
                operation: OperationKey::new([send_op; 32]),
                network: NETWORK,
            })
            .await
            .unwrap()
        else {
            panic!("expected challenge");
        };
        let message = self.sms.captured().last().cloned().expect("captured SMS");
        Proof {
            origin,
            browser,
            challenge: id,
            code: *message.code.expose(),
        }
    }

    async fn verify(
        &self,
        phone: &str,
        proof: &Proof,
        guess: Option<&str>,
        key: u8,
    ) -> Result<VerifyResult, kernel::error::DomainError> {
        self.identity
            .verify_otp()
            .execute(VerifyInput {
                phone,
                code: guess.unwrap_or_else(|| std::str::from_utf8(&proof.code).unwrap()),
                browser: proof.browser,
                network: NETWORK,
                challenge: proof.challenge,
                operation: OperationKey::new([key; 32]),
                origin: &proof.origin,
            })
            .await
    }

    fn deletion(&self) -> RequestDeletion<'_> {
        RequestDeletion {
            access: self.identity.access(),
            settings: &self.settings,
            otps: &*self.identity.otps,
            ids: &*self.identity.ids,
            analytics: &*self.identity.analytics,
            review_lifetime: Duration::minutes(2),
        }
    }

    async fn freeze(
        &self,
        bearer: &Bearer,
        account: AccountId,
        amount: u64,
        decision: u8,
        operation: u8,
    ) -> FrozenDeletion {
        let deletion = self.deletion();
        let quote = DisclosureQuote {
            account,
            amount: Tokens(amount),
            decision: OperationKey::new([decision; 32]),
        };
        let Disclosure::Reviewed(review) = deletion.review(bearer, Some(quote)).await.unwrap()
        else {
            panic!("expected reviewed disclosure");
        };
        let Confirmation::Confirmed(request) = deletion
            .confirm(
                bearer,
                &review,
                Some(quote),
                OperationKey::new([operation; 32]),
                true,
            )
            .await
            .unwrap()
        else {
            panic!("expected pending deletion");
        };
        request
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one funnel is followed end to end across every committed and refused outcome"
)]
#[tokio::test]
async fn auth_and_deletion_events_match_committed_outcomes_without_secrets() {
    let f = Fixture::new([
        SubmissionOutcome::Rejected, // F1 primary (failover below)
        SubmissionOutcome::Accepted, // F1 secondary
        SubmissionOutcome::Unknown,  // F3 first attempt (Unknown never auto-falls back)
        SubmissionOutcome::Accepted, // F3 resend
        SubmissionOutcome::Accepted, // F5 restore issuance
        SubmissionOutcome::Accepted, // rollback-flow issuance
    ])
    .await;

    // F1: prompt at capture; provider failover; then one committed sign-in.
    let proof1 = f.issue(PHONE, 1, 11).await;
    let prompt = AnalyticsEvent::AuthPromptShown {
        origin: OriginCategory::AccountAccess,
    };
    assert_eq!(
        f.count(&prompt),
        1,
        "prompt belongs to the committed capture"
    );
    assert_eq!(
        f.count(&AnalyticsEvent::AuthCodeFailed {
            provider: ProviderSlot::Primary,
            reason: AuthFailure::Rejected,
        }),
        1
    );
    assert_eq!(
        f.count(&AnalyticsEvent::AuthCodeSent {
            provider: ProviderSlot::Secondary,
        }),
        1
    );
    assert_eq!(
        f.count(&AnalyticsEvent::AuthCodeSent {
            provider: ProviderSlot::Primary,
        }),
        0,
        "a refused primary acceptance is not a sent event"
    );
    let wrong = if proof1.code == *b"000000" {
        "111111"
    } else {
        "000000"
    };
    assert!(
        matches!(
            f.verify(PHONE, &proof1, Some(wrong), 70).await.unwrap(),
            VerifyResult::WrongCode
        ),
        "a wrong code must reach the delivered refusal"
    );
    assert_eq!(
        f.events()
            .iter()
            .filter(|event| matches!(event, AnalyticsEvent::AuthCompleted { .. }))
            .count(),
        0,
        "no success event for a wrong code"
    );
    let VerifyResult::Authenticated {
        account,
        bearer: bearer1,
        ..
    } = f.verify(PHONE, &proof1, None, 71).await.unwrap()
    else {
        panic!("expected authentication from the captured code");
    };
    let completed_new = AnalyticsEvent::AuthCompleted {
        account,
        origin: OriginCategory::AccountAccess,
        new_account: true,
    };
    assert_eq!(f.count(&completed_new), 1);
    assert_eq!(
        f.state().analytics.get(&OperationKey::new([71; 32])),
        Some(&completed_new),
        "the completed event keys on the verification operation"
    );
    // Idempotent replay of the same committed verification adds nothing.
    assert!(
        matches!(
            f.verify(PHONE, &proof1, None, 71).await.unwrap(),
            VerifyResult::AlreadyCommitted { .. }
        ),
        "replay must reconcile, not re-authenticate: {bearer1:?}"
    );
    assert_eq!(f.count(&completed_new), 1, "replay must not duplicate");

    // F2: an explicit cancellation is recorded once, under its own bounded category.
    let origin2 = f
        .capture(
            2,
            Intent::TryOn {
                style: ItemRef::new([20; 16]),
                garment: ItemRef::new([21; 16]),
                target: TryOnTarget::ExistingPhoto(ItemRef::new([22; 16])),
                paid: false,
            },
        )
        .await;
    assert_eq!(
        f.count(&AnalyticsEvent::AuthPromptShown {
            origin: OriginCategory::TryOn,
        }),
        1
    );
    let browser2 = BindingDigest::new([2; 32]);
    f.identity
        .origins()
        .cancel(browser2, &origin2)
        .await
        .unwrap();
    let cancelled = AnalyticsEvent::AuthCancelled {
        origin: OriginCategory::TryOn,
    };
    assert_eq!(f.count(&cancelled), 1);
    assert!(
        f.identity
            .origins()
            .cancel(browser2, &origin2)
            .await
            .is_err(),
        "the second cancellation attempt must be refused"
    );
    assert_eq!(
        f.count(&cancelled),
        1,
        "a refused cancellation records nothing"
    );

    // F3: an unknown disposition records a failure but no success; the resend returning
    // a fresh code completes as returning, not new.
    let origin3 = f.capture(3, Intent::Account(AccountSection::Account)).await;
    let browser3 = BindingDigest::new([3; 32]);
    let SendResult::Challenge { .. } = f
        .identity
        .request_otp()
        .execute(SendRequest {
            phone: PHONE,
            browser: browser3,
            operation: OperationKey::new([13; 32]),
            network: NETWORK,
        })
        .await
        .unwrap()
    else {
        panic!("expected challenge");
    };
    assert_eq!(
        f.count(&AnalyticsEvent::AuthCodeFailed {
            provider: ProviderSlot::Primary,
            reason: AuthFailure::Unknown,
        }),
        1
    );
    assert_eq!(
        f.count(&AnalyticsEvent::AuthCodeSent {
            provider: ProviderSlot::Primary,
        }),
        0,
        "an unclassified outcome is not provider acceptance"
    );
    assert!(
        !f.events().iter().any(|event| matches!(
            event,
            AnalyticsEvent::AuthCodeFailed {
                provider: ProviderSlot::Secondary,
                ..
            }
        )),
        "Unknown must not trigger a secondary dispatch"
    );
    f.clock.advance(Duration::SECOND);
    let SendResult::Challenge { id: id3, .. } = f
        .identity
        .request_otp()
        .execute(SendRequest {
            phone: PHONE,
            browser: browser3,
            operation: OperationKey::new([31; 32]),
            network: NETWORK,
        })
        .await
        .unwrap()
    else {
        panic!("expected resend challenge");
    };
    let code3 = *f.sms.captured().last().unwrap().code.expose();
    let proof3 = Proof {
        origin: origin3,
        browser: browser3,
        challenge: id3,
        code: code3,
    };
    let VerifyResult::Authenticated {
        account: account3,
        bearer: bearer3,
        ..
    } = f.verify(PHONE, &proof3, None, 32).await.unwrap()
    else {
        panic!("expected returning authentication");
    };
    assert_eq!(account3, account, "the same phone returns the same account");
    let completed_returning = AnalyticsEvent::AuthCompleted {
        account,
        origin: OriginCategory::AccountAccess,
        new_account: false,
    };
    assert_eq!(f.count(&completed_returning), 1);
    assert_eq!(
        f.count(&completed_new),
        1,
        "new and returning stay distinct"
    );

    // F4: only a committed confirmation records the request, with the disclosed balance.
    let deletion = f.deletion();
    let quote = DisclosureQuote {
        account,
        amount: Tokens(120),
        decision: OperationKey::new([40; 32]),
    };
    let Disclosure::Reviewed(review) = deletion.review(&bearer3, Some(quote)).await.unwrap() else {
        panic!("expected reviewed disclosure");
    };
    assert!(
        matches!(
            deletion
                .confirm(
                    &bearer3,
                    &review,
                    Some(quote),
                    OperationKey::new([41; 32]),
                    false
                )
                .await
                .unwrap(),
            Confirmation::Cancelled
        ),
        "the delivered flow must accept an explicit cancellation"
    );
    assert!(
        matches!(
            deletion
                .confirm(&bearer3, &review, None, OperationKey::new([41; 32]), true)
                .await
                .unwrap(),
            Confirmation::Unavailable
        ),
        "the delivered flow must refuse without a trusted quote"
    );
    let requested = AnalyticsEvent::AccountDeletionRequested {
        account,
        disclosed: Tokens(120),
    };
    assert_eq!(
        f.count(&requested),
        0,
        "cancelled and refused confirmations record nothing"
    );
    assert!(
        matches!(
            deletion
                .confirm(
                    &bearer3,
                    &review,
                    Some(quote),
                    OperationKey::new([41; 32]),
                    true
                )
                .await
                .unwrap(),
            Confirmation::Confirmed(_)
        ),
        "the delivered flow must commit an explicit confirmation"
    );
    assert_eq!(f.count(&requested), 1);
    assert_eq!(
        f.state().analytics.get(&OperationKey::new([41; 32])),
        Some(&requested),
        "the requested event keys on the confirmation operation"
    );
    assert!(
        matches!(
            deletion
                .confirm(
                    &bearer3,
                    &review,
                    Some(quote),
                    OperationKey::new([41; 32]),
                    true
                )
                .await
                .unwrap(),
            Confirmation::Confirmed(_)
        ),
        "reconciling the same committed request must stay Confirmed"
    );
    assert_eq!(f.count(&requested), 1, "no duplicate after reconciliation");

    // F5: a fresh pending-lifecycle sign-in restores the same account exactly once.
    let proof5 = f.issue(PHONE, 5, 15).await;
    let VerifyResult::Authenticated {
        account: restored_id,
        bearer: bearer5,
        ..
    } = f.verify(PHONE, &proof5, None, 51).await.unwrap()
    else {
        panic!("expected the pending account to restore");
    };
    assert_eq!(restored_id, account);
    let restored = AnalyticsEvent::AccountRestored { account };
    assert_eq!(f.count(&restored), 1);
    assert_eq!(
        f.count(&completed_returning),
        2,
        "restore completes as returning"
    );
    assert!(
        matches!(
            f.verify(PHONE, &proof5, None, 51).await.unwrap(),
            VerifyResult::AlreadyCommitted { .. }
        ),
        "replaying the restore verification must reconcile"
    );
    assert_eq!(f.count(&restored), 1, "a replay restores nothing again");

    // F6: a second freeze matures and the sweep erases identity — but with no owner
    // dispositions present in 002, no product-wide final event may fire.
    let frozen = f.freeze(&bearer5, account, 90, 43, 44).await;
    assert_eq!(
        f.count(&AnalyticsEvent::AccountDeletionRequested {
            account,
            disclosed: Tokens(90),
        }),
        1
    );
    f.clock.advance(Duration::days(31));
    let finalise = FinaliseDeletion {
        uow: &*f.identity.uow,
        clock: &*f.identity.clock,
        accounts: &*f.identity.accounts,
        audit: &*f.identity.audit,
    };
    let due = finalise
        .scan(None, NonZeroU32::new(16).unwrap())
        .await
        .unwrap();
    assert_eq!(
        due.len(),
        1,
        "only the still-pending request is due: {frozen:?}"
    );
    assert!(finalise.finalise(due[0]).await.unwrap());
    assert!(
        !f.events()
            .iter()
            .any(|event| matches!(event, AnalyticsEvent::AccountDeletedFinal { .. })),
        "identity erasure alone is not the product-wide final event"
    );

    // R: a rolled-back verification records nothing for its operation.
    let proof_r = f.issue(OTHER, 6, 16).await;
    let before = f.state().analytics;
    f.store.fail_identity_write(IdentityWrite::InsertSession);
    assert!(
        f.verify(OTHER, &proof_r, None, 61).await.is_err(),
        "the injected fault must fail the committing verification"
    );
    assert_eq!(
        f.state().analytics,
        before,
        "no success event survives a rollback"
    );

    // Whole-run totals: five prompts (four account-access, one try-on), four sends,
    // two failures, three completions, one cancellation, two requests, one restore.
    let events = f.events();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, AnalyticsEvent::AuthPromptShown { .. }))
            .count(),
        5
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, AnalyticsEvent::AuthCodeSent { .. }))
            .count(),
        4
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, AnalyticsEvent::AuthCodeFailed { .. }))
            .count(),
        2
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, AnalyticsEvent::AuthCompleted { .. }))
            .count(),
        3
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, AnalyticsEvent::AuthCancelled { .. }))
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, AnalyticsEvent::AccountDeletionRequested { .. }))
            .count(),
        2
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, AnalyticsEvent::AccountRestored { .. }))
            .count(),
        1
    );
    assert_eq!(
        events.len(),
        18,
        "exactly the committed facts were recorded"
    );

    // No secret material in any recorded payload.
    let rendering = events
        .iter()
        .map(|event| format!("{event:?}"))
        .collect::<Vec<_>>()
        .join(" ");
    for secret in [PHONE, OTHER, "+98", "127.0.0.1"] {
        assert!(
            !rendering.contains(secret),
            "forbidden material reached analytics: {secret}"
        );
    }
    for code in [
        String::from_utf8(proof1.code.to_vec()).unwrap(),
        String::from_utf8(code3.to_vec()).unwrap(),
        String::from_utf8(proof5.code.to_vec()).unwrap(),
        String::from_utf8(proof_r.code.to_vec()).unwrap(),
    ] {
        assert!(
            !rendering.contains(&code),
            "a delivered OTP code reached analytics: {code}"
        );
    }
    assert!(rendering.contains("Tokens(120)") && rendering.contains("Tokens(90)"));
}
