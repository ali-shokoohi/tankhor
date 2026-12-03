use identity::{
    application::{access::CurrentAccount, origins::OriginFlows},
    domain::origin::{Effect, Intent, ItemRef, Origin, PriorSelection},
    ports::{
        AccountRecord, AccountState, Bearer, BindingDigest, EncryptedPhone, MockAccountRepository,
        MockAnalyticsRepository, MockIdentityCrypto, MockOriginRepository, MockSessionRepository,
        OperationKey, OriginClaims, OriginDisposition, OriginRecord, OriginTake, PhoneDigest,
        PhoneRecord, Preferences, ResumeAuthority, SessionDigest, SessionRecord, SignedOrigin,
    },
};
use kernel::{
    ids::{AccountId, UserSessionId},
    locale::{Locale, Theme},
    ports::{
        clock::MockClock,
        unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
    },
};
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const FLOW: BindingDigest = BindingDigest::new([1; 32]);
const KEY: OperationKey = OperationKey::new([2; 32]);
const ACTION: OperationKey = OperationKey::new([3; 32]);
const DIGEST: SessionDigest = SessionDigest::new([4; 32]);

fn claims() -> OriginClaims {
    OriginClaims {
        origin: KEY,
        browser: FLOW,
        expires_at: NOW + Duration::minutes(2),
    }
}

fn selection() -> Origin {
    let garment = ItemRef::new([5; 16]);
    Origin::new(PriorSelection::Garment(garment), Intent::SetAside(garment))
}

fn record() -> OriginRecord {
    OriginRecord {
        key: KEY,
        browser: FLOW,
        expires_at: claims().expires_at,
        selection: selection().encode().unwrap(),
    }
}

fn reference() -> SignedOrigin {
    SignedOrigin::from_envelope(vec![6; 64])
}

fn account_id() -> AccountId {
    "019a53a0-0000-7000-8000-000000000012".parse().unwrap()
}

struct Harness {
    uow: MockUnitOfWork,
    origins: MockOriginRepository,
    clock: MockClock,
    crypto: MockIdentityCrypto,
    analytics: MockAnalyticsRepository,
    sessions: MockSessionRepository,
    accounts: MockAccountRepository,
}

impl Harness {
    fn new() -> Self {
        Self {
            uow: MockUnitOfWork::new(),
            origins: MockOriginRepository::new(),
            clock: MockClock::new(),
            crypto: MockIdentityCrypto::new(),
            analytics: MockAnalyticsRepository::new(),
            sessions: MockSessionRepository::new(),
            accounts: MockAccountRepository::new(),
        }
    }

    fn flows(&self) -> OriginFlows<'_> {
        OriginFlows {
            uow: &self.uow,
            origins: &self.origins,
            clock: &self.clock,
            crypto: &self.crypto,
            analytics: &self.analytics,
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

    fn begin(&mut self, mode: TransactionMode, sequence: &mut mockall::Sequence) {
        self.uow
            .expect_begin()
            .withf(move |observed| *observed == mode)
            .once()
            .in_sequence(sequence)
            .returning(|mode| Ok(TxHandle::new(StoreId::new(), mode, ())));
    }

    fn verify_reference(&mut self) {
        self.crypto
            .expect_verify_origin()
            .withf(|origin| *origin == reference())
            .once()
            .returning(|_| Ok(claims()));
    }

    fn active_session(&mut self, generation: u64) {
        self.crypto
            .expect_digest_bearer()
            .withf(|bearer| bearer.expose() == &[7; 32])
            .once()
            .return_const(Ok(DIGEST));
        self.sessions
            .expect_find_session()
            .withf(|_, digest| *digest == DIGEST)
            .once()
            .returning(move |_, _| {
                Ok(Some(SessionRecord {
                    id: "019a53a0-0000-7000-8000-000000000013"
                        .parse::<UserSessionId>()
                        .unwrap(),
                    account: account_id(),
                    digest: DIGEST,
                    generation,
                    issued_at: NOW - Duration::seconds(1),
                    expires_at: NOW + Duration::minutes(5),
                    revoked_at: None,
                }))
            });
        self.accounts
            .expect_lock_account()
            .withf(|_, id| *id == account_id())
            .once()
            .returning(|_, _| {
                Ok(Some(AccountRecord {
                    id: account_id(),
                    phone: PhoneRecord {
                        digest: PhoneDigest::new([8; 32]),
                        encrypted: EncryptedPhone::from_envelope(vec![9; 64]),
                    },
                    state: AccountState::Active,
                    generation: 2,
                    phone_version: 1,
                    version: 1,
                    preferences: Preferences {
                        locale: Locale::Fa,
                        theme: Theme::System,
                    },
                }))
            });
    }
}

#[tokio::test]
async fn capture_commits_bound_selection_before_returning_signed_reference() {
    let mut harness = Harness::new();
    let mut sequence = mockall::Sequence::new();
    harness
        .crypto
        .expect_issue_bearer()
        .once()
        .return_const(Ok(Bearer::from_bytes(*KEY.as_bytes())));
    harness.clock.expect_now().once().return_const(Ok(NOW));
    harness
        .crypto
        .expect_sign_origin()
        .withf(|value| *value == claims())
        .once()
        .returning(|_| Ok(reference()));
    harness.begin(TransactionMode::ReadWrite, &mut sequence);
    harness
        .origins
        .expect_put_origin()
        .withf(|_, stored| *stored == record())
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(()));
    harness
        .analytics
        .expect_record()
        .once()
        .in_sequence(&mut sequence)
        .withf(|_, key, at, event| {
            *key == KEY
                && *at == NOW
                && *event
                    == identity::ports::AnalyticsEvent::AuthPromptShown {
                        origin: identity::ports::OriginCategory::SetAside,
                    }
        })
        .returning(|_, _, _, _| Ok(()));
    harness
        .uow
        .expect_commit()
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(()));
    assert_eq!(
        harness
            .flows()
            .capture(FLOW, &selection(), Duration::minutes(2))
            .await
            .unwrap(),
        reference()
    );
}

#[tokio::test]
async fn cancel_takes_previous_view_without_action() {
    let mut harness = Harness::new();
    let mut sequence = mockall::Sequence::new();
    harness.verify_reference();
    harness.begin(TransactionMode::ReadWrite, &mut sequence);
    harness
        .clock
        .expect_now()
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(NOW));
    harness
        .origins
        .expect_take_origin()
        .withf(|_, key, browser, kind, now| {
            *key == KEY && *browser == FLOW && *kind == OriginDisposition::Cancel && *now == NOW
        })
        .once()
        .in_sequence(&mut sequence)
        .returning(|_, _, _, _, _| {
            Ok(OriginTake {
                record: record(),
                disposition: OriginDisposition::Cancel,
                action_key: ACTION,
            })
        });
    harness
        .analytics
        .expect_record()
        .once()
        .in_sequence(&mut sequence)
        .withf(|_, key, at, event| {
            *key == identity::domain::analytics::derive_event_key(
                &KEY,
                identity::domain::analytics::CANCELLED,
            ) && *at == NOW
                && *event
                    == identity::ports::AnalyticsEvent::AuthCancelled {
                        origin: identity::ports::OriginCategory::SetAside,
                    }
        })
        .returning(|_, _, _, _| Ok(()));
    harness
        .uow
        .expect_commit()
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(()));
    assert_eq!(
        harness.flows().cancel(FLOW, &reference()).await.unwrap(),
        *selection().cancel()
    );
}

#[tokio::test]
async fn resume_reads_committed_key_and_rechecks_current_permission() {
    for allowed in [false, true] {
        let mut harness = Harness::new();
        let mut sequence = mockall::Sequence::new();
        harness.verify_reference();
        harness.begin(TransactionMode::ReadOnly, &mut sequence);
        harness.active_session(2);
        harness.clock.expect_now().times(2).return_const(Ok(NOW));
        harness
            .origins
            .expect_read_disposition()
            .withf(|_, origin, browser| *origin == KEY && *browser == FLOW)
            .once()
            .in_sequence(&mut sequence)
            .returning(|_, _, _| {
                Ok(Some(OriginTake {
                    record: record(),
                    disposition: OriginDisposition::Resume,
                    action_key: ACTION,
                }))
            });
        harness
            .origins
            .expect_read_resume()
            .withf(|_, origin, browser| *origin == KEY && *browser == FLOW)
            .once()
            .in_sequence(&mut sequence)
            .returning(|_, _, _| {
                Ok(Some(ResumeAuthority {
                    account: account_id(),
                    challenge: "019a53a0-0000-7000-8000-000000000014".parse().unwrap(),
                    operation: KEY,
                }))
            });
        let mut checks = 0;
        let result = harness
            .flows()
            .resume(
                &harness.access(),
                FLOW,
                &reference(),
                &Bearer::from_bytes([7; 32]),
                |account, intent, effect| {
                    checks += 1;
                    assert_eq!(
                        (account, intent, effect),
                        (account_id(), selection().resume().0, Effect::SaveOnce)
                    );
                    allowed
                },
            )
            .await;
        assert_eq!(checks, 1);
        if allowed {
            let handoff = result.unwrap();
            assert_eq!(
                (
                    handoff.account,
                    handoff.action_key,
                    &handoff.intent,
                    handoff.effect
                ),
                (
                    account_id(),
                    ACTION,
                    selection().resume().0,
                    Effect::SaveOnce
                )
            );
        } else {
            assert!(result.is_err());
        }
    }
}

#[tokio::test]
async fn current_account_requires_a_cookie_and_current_generation() {
    assert!(
        Harness::new()
            .access()
            .execute(None)
            .await
            .unwrap()
            .is_none()
    );
    for generation in [1, 2] {
        let mut harness = Harness::new();
        harness.begin(TransactionMode::ReadOnly, &mut mockall::Sequence::new());
        harness.active_session(generation);
        harness.clock.expect_now().once().return_const(Ok(NOW));
        let account = harness
            .access()
            .execute(Some(&Bearer::from_bytes([7; 32])))
            .await
            .unwrap();
        assert_eq!(
            account.map(|profile| profile.account),
            (generation == 2).then(account_id)
        );
    }
}
