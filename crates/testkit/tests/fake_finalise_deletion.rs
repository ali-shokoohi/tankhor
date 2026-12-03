use std::num::NonZeroU32;

use identity::{
    application::finalise_deletion::FinaliseDeletion,
    ports::{
        AccountRecord, AccountRepository, AccountState, BindingDigest, ChallengeRecord,
        ChallengeState, ChangeProof, ChangeProofId, ChangeScope, DueDeletion, EncryptedPhone,
        FrozenDeletion, IdentityAuditEvent, NetworkRateKey, OperationKey, OriginRecord,
        OriginRepository, OtpBinding, OtpDigest, OtpRepository, PhoneDigest, PhoneRateKey,
        PhoneRecord, Preferences, RateCharge, RateDecision, RateLimiter, RatePolicy, RatePurpose,
        SessionDigest, SessionRecord, SessionRepository, Tokens,
    },
};
use kernel::{
    locale::{Locale, Theme},
    ports::unit_of_work::{TransactionMode, UnitOfWork},
};
use testkit::fakes::{
    clock::FixedClock,
    identity::{
        FakeAccountRepository, FakeIdentityAuditRepository, FakeOriginRepository,
        FakeOtpRepository, FakeRateLimiter, FakeSessionRepository, IdentityState, IdentityWrite,
    },
    store::FakeStore,
    unit_of_work::FakeUnitOfWork,
};
use time::{Duration, OffsetDateTime};

const START: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const DEADLINE: OffsetDateTime = START.saturating_add(Duration::days(30));
const PHONE: PhoneDigest = PhoneDigest::new([1; 32]);
const BROWSER: BindingDigest = BindingDigest::new([2; 32]);

fn charge(now: OffsetDateTime) -> RateCharge {
    RateCharge {
        subject: PHONE,
        phone: PhoneRateKey::new([12; 32]),
        network: NetworkRateKey::new([13; 32]),
        purpose: RatePurpose::Verify,
        now,
        policy: RatePolicy {
            phone_limit: NonZeroU32::MIN,
            network_limit: NonZeroU32::new(4).unwrap(),
            window: Duration::minutes(5),
        },
    }
}

struct Fixture {
    store: FakeStore,
    uow: FakeUnitOfWork,
    accounts: FakeAccountRepository,
    audit: FakeIdentityAuditRepository,
    clock: FixedClock,
    terms: FrozenDeletion,
}

impl Fixture {
    #[expect(
        clippy::too_many_lines,
        reason = "one fixture establishes every identity record subject to erasure"
    )]
    async fn pending() -> Self {
        let store = FakeStore::new();
        let uow = FakeUnitOfWork::new(store.clone());
        let accounts = FakeAccountRepository::new(store.clone());
        let otps = FakeOtpRepository::new(store.clone());
        let sessions = FakeSessionRepository::new(store.clone());
        let origins = FakeOriginRepository::new(store.clone());
        let audit = FakeIdentityAuditRepository::new(store.clone());
        let account = AccountRecord {
            id: "019a53a0-0000-7000-8000-000000000031".parse().unwrap(),
            phone: PhoneRecord {
                digest: PHONE,
                encrypted: EncryptedPhone::from_envelope(vec![1]),
            },
            state: AccountState::Active,
            generation: 1,
            phone_version: 1,
            version: 1,
            preferences: Preferences {
                locale: Locale::En,
                theme: Theme::Dark,
            },
        };
        let terms = FrozenDeletion {
            id: "019a53a0-0000-7000-8000-000000000032".parse().unwrap(),
            account: account.id,
            operation: OperationKey::new([3; 32]),
            accepted_at: START,
            deadline: DEADLINE,
            setting: "019a53a0-0000-7000-8000-000000000033".parse().unwrap(),
            disclosed: Tokens(120),
        };
        let mut tx = uow.begin(TransactionMode::ReadWrite).await.unwrap();
        accounts
            .resolve_verified_phone(&mut tx, &account)
            .await
            .unwrap();
        let binding = OtpBinding::NewPhone(ChangeScope {
            account: account.id,
            phone_version: 1,
            phone: PhoneDigest::new([4; 32]),
            flow: OperationKey::new([5; 32]),
        });
        otps.issue_challenge(
            &mut tx,
            &ChallengeRecord {
                id: "019a53a0-0000-7000-8000-000000000034".parse().unwrap(),
                phone: PhoneDigest::new([4; 32]),
                browser: BROWSER,
                binding,
                digest: OtpDigest::new([6; 32]),
                expires_at: START + Duration::minutes(2),
                resend_at: START + Duration::seconds(30),
                attempts_left: 3,
                state: ChallengeState::Pending,
                operation: OperationKey::new([7; 32]),
            },
            START,
        )
        .await
        .unwrap();
        otps.put_change_proof(
            &mut tx,
            &ChangeProof {
                id: ChangeProofId::new([8; 32]),
                binding,
                expires_at: START + Duration::minutes(2),
                consumed_at: None,
            },
        )
        .await
        .unwrap();
        sessions
            .insert_session(
                &mut tx,
                &SessionRecord {
                    id: "019a53a0-0000-7000-8000-000000000035".parse().unwrap(),
                    account: account.id,
                    digest: SessionDigest::new([9; 32]),
                    generation: 1,
                    issued_at: START,
                    expires_at: START + Duration::days(40),
                    revoked_at: None,
                },
            )
            .await
            .unwrap();
        origins
            .put_origin(
                &mut tx,
                &OriginRecord {
                    key: OperationKey::new([10; 32]),
                    browser: BROWSER,
                    expires_at: START + Duration::minutes(2),
                    selection: vec![1, 2],
                },
            )
            .await
            .unwrap();
        accounts
            .freeze_deletion(&mut tx, &terms, account.version)
            .await
            .unwrap();
        uow.commit(tx).await.unwrap();
        Self {
            store,
            accounts,
            uow,
            audit,
            clock: FixedClock::new(DEADLINE),
            terms,
        }
    }

    fn sweep(&self) -> FinaliseDeletion<'_> {
        FinaliseDeletion {
            uow: &self.uow,
            clock: &self.clock,
            accounts: &self.accounts,
            audit: &self.audit,
        }
    }

    fn state(&self) -> IdentityState {
        self.store.try_read_committed().unwrap().identity
    }

    fn candidate(&self) -> DueDeletion {
        DueDeletion {
            request: self.terms.id,
            deadline: self.terms.deadline,
        }
    }
}

#[tokio::test]
async fn day31_scrubs_identity_once_without_claiming_settlement() {
    let f = Fixture::pending().await;
    f.clock.advance(Duration::days(1));
    let at = DEADLINE + Duration::days(1);
    let limit = NonZeroU32::new(1).unwrap();
    let rates = FakeRateLimiter::new(f.store.clone());
    let mut tx = f.uow.begin(TransactionMode::ReadWrite).await.unwrap();
    assert_eq!(
        rates.charge_pair(&mut tx, &charge(at)).await.unwrap(),
        RateDecision::Allowed
    );
    f.uow.commit(tx).await.unwrap();
    assert_eq!(
        f.sweep().scan(None, limit).await.unwrap(),
        vec![f.candidate()]
    );
    f.store.fail_identity_write(IdentityWrite::Audit);
    assert!(f.sweep().finalise(f.candidate()).await.is_err());
    let state = f.state();
    assert_eq!(state.pending.get(&f.terms.id), Some(&f.terms));
    assert_eq!(state.accounts[&f.terms.account].phone.digest, PHONE);
    assert_eq!(
        (
            state.sessions.len(),
            state.challenges.len(),
            state.origins.len(),
            state.proofs.len()
        ),
        (1, 1, 1, 1)
    );
    assert!(state.erased.is_empty() && state.audit.is_empty());

    let first_sweep = f.sweep();
    let restarted_sweep = f.sweep();
    let (first, second) = tokio::join!(
        first_sweep.finalise(f.candidate()),
        restarted_sweep.finalise(f.candidate())
    );
    assert_ne!(first.unwrap(), second.unwrap());
    assert!(!f.sweep().finalise(f.candidate()).await.unwrap());
    assert!(f.sweep().scan(None, limit).await.unwrap().is_empty());
    let state = f.state();
    assert!(state.accounts.is_empty() && state.pending.is_empty() && state.sessions.is_empty());
    assert!(state.challenges.is_empty() && state.origins.is_empty() && state.proofs.is_empty());
    let mut tx = f.uow.begin(TransactionMode::ReadWrite).await.unwrap();
    assert_eq!(
        rates.charge_pair(&mut tx, &charge(at)).await.unwrap(),
        RateDecision::Allowed
    );
    f.uow.rollback(tx).await.unwrap();
    assert_eq!(
        state.erased.into_iter().collect::<Vec<_>>(),
        vec![f.terms.id]
    );
    assert_eq!(
        state.audit.into_values().collect::<Vec<_>>(),
        vec![IdentityAuditEvent::IdentityErased {
            request: f.terms.id,
            occurred_at: at,
        }]
    );
}

#[tokio::test]
async fn stale_candidate_cannot_erase_later_request_after_restore() {
    let f = Fixture::pending().await;
    let mut tx = f.uow.begin(TransactionMode::ReadWrite).await.unwrap();
    let account = f
        .accounts
        .restore_account(&mut tx, f.terms.id, DEADLINE - Duration::SECOND)
        .await
        .unwrap();
    let next = FrozenDeletion {
        id: "019a53a0-0000-7000-8000-000000000036".parse().unwrap(),
        operation: OperationKey::new([11; 32]),
        accepted_at: DEADLINE - Duration::SECOND,
        deadline: DEADLINE + Duration::days(30),
        ..f.terms.clone()
    };
    f.accounts
        .freeze_deletion(&mut tx, &next, account.version)
        .await
        .unwrap();
    f.uow.commit(tx).await.unwrap();
    assert!(!f.sweep().finalise(f.candidate()).await.unwrap());
    assert_eq!(f.state().pending.get(&next.id), Some(&next));
    assert!(f.state().audit.is_empty());
}
