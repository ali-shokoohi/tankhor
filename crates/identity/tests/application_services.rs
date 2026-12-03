//! In-crate exercises for `IdentityServices`: every builder must hand the identical
//! injected ports to its service, and every delegating helper must forward to exactly
//! one port call (or refuse before any transaction starts).
use std::sync::Arc;

use identity::{
    application::services::{ChangeContext, IdentityServices},
    domain::{
        analytics::{DISPATCH_PRIMARY, DISPATCH_SECONDARY, derive_event_key},
        otp::OtpPolicy,
    },
    ports::{
        AccountRecord, AccountState, AnalyticsEvent, AuthFailure, Bearer, BindingDigest,
        EncryptedPhone, MockAccountRepository, MockAnalyticsRepository,
        MockIdentityAuditRepository, MockIdentityCrypto, MockOriginRepository, MockOtpRepository,
        MockRateLimiter, MockSessionRepository, MockSmsSender, OperationKey, OriginClaims,
        PhoneDigest, PhoneNumber, Preferences, ProviderSlot, RatePolicy, SessionDigest,
        SessionRecord, SignedOrigin,
    },
};
use kernel::{
    error::ErrorCode,
    ids::{AccountId, DeletionRequestId, UserChallengeId, UserSessionId},
    locale::{Locale, Theme},
    ports::{
        clock::MockClock,
        id_generator::MockIdGenerator,
        unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
    },
};
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
const BINDING: BindingDigest = BindingDigest::new([11; 32]);
const OTHER_BINDING: BindingDigest = BindingDigest::new([12; 32]);
const SESSION: SessionDigest = SessionDigest::new([13; 32]);
const PHONE: PhoneDigest = PhoneDigest::new([14; 32]);
const OPERATION: OperationKey = OperationKey::new([15; 32]);

fn account_id() -> AccountId {
    "019a53a0-0000-7000-8000-000000000051".parse().unwrap()
}

fn session_id() -> UserSessionId {
    "019a53a0-0000-7000-8000-000000000052".parse().unwrap()
}

fn deletion_id() -> DeletionRequestId {
    "019a53a0-0000-7000-8000-000000000053".parse().unwrap()
}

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

#[expect(
    clippy::too_many_arguments,
    reason = "the composition struct has one field per port"
)]
fn assemble(
    uow: MockUnitOfWork,
    accounts: MockAccountRepository,
    otps: MockOtpRepository,
    sessions: MockSessionRepository,
    origins: MockOriginRepository,
    rates: MockRateLimiter,
    clock: MockClock,
    ids: MockIdGenerator,
    crypto: MockIdentityCrypto,
    audit: MockIdentityAuditRepository,
    analytics: MockAnalyticsRepository,
    primary: MockSmsSender,
    secondary: MockSmsSender,
) -> IdentityServices {
    IdentityServices {
        uow: Arc::new(uow),
        accounts: Arc::new(accounts),
        otps: Arc::new(otps),
        sessions: Arc::new(sessions),
        origins: Arc::new(origins),
        rates: Arc::new(rates),
        clock: Arc::new(clock),
        ids: Arc::new(ids),
        crypto: Arc::new(crypto),
        audit: Arc::new(audit),
        analytics: Arc::new(analytics),
        primary: Arc::new(primary),
        secondary: Arc::new(secondary),
        otp_policy: policy(),
        session_lifetime: Duration::days(30),
        origin_lifetime: Duration::minutes(10),
        proof_lifetime: Duration::minutes(10),
        approval_lifetime: Duration::hours(24),
    }
}

fn services() -> IdentityServices {
    let mut clock = MockClock::new();
    clock.expect_now().returning(|| Ok(NOW));
    assemble(
        MockUnitOfWork::new(),
        MockAccountRepository::new(),
        MockOtpRepository::new(),
        MockSessionRepository::new(),
        MockOriginRepository::new(),
        MockRateLimiter::new(),
        clock,
        MockIdGenerator::new(),
        MockIdentityCrypto::new(),
        MockIdentityAuditRepository::new(),
        MockAnalyticsRepository::new(),
        MockSmsSender::new(),
        MockSmsSender::new(),
    )
}

#[test]
fn every_builder_hands_the_injected_ports_to_its_service() {
    let web = services();
    let access = web.access();
    assert!(std::ptr::eq(access.uow, &*web.uow));
    assert!(std::ptr::eq(access.accounts, &*web.accounts));
    assert!(std::ptr::eq(access.sessions, &*web.sessions));
    assert!(std::ptr::eq(access.crypto, &*web.crypto));
    let flows = web.origins();
    assert!(std::ptr::eq(flows.origins, &*web.origins));
    assert!(std::ptr::eq(flows.analytics, &*web.analytics));
    let send = web.request_otp();
    assert!(std::ptr::eq(send.otps, &*web.otps));
    assert!(std::ptr::eq(send.primary, &*web.primary));
    assert!(std::ptr::eq(send.secondary, &*web.secondary));
    assert_eq!(send.policy, policy());
    let verify = web.verify_otp();
    assert!(std::ptr::eq(verify.origins, &*web.origins));
    assert!(std::ptr::eq(verify.rates, &*web.rates));
    assert_eq!(verify.session_lifetime, Duration::days(30));
}

#[tokio::test]
async fn crypto_delegations_forward_exactly_once() {
    let mut crypto = MockIdentityCrypto::new();
    crypto
        .expect_issue_bearer()
        .once()
        .returning(|| Ok(Bearer::from_bytes([21; 32])));
    crypto
        .expect_browser_csrf()
        .once()
        .withf(|flow| flow == &Bearer::from_bytes([21; 32]))
        .returning(|_| Ok([22; 32]));
    crypto
        .expect_bind_browser_flow()
        .once()
        .returning(|_, _| Ok(BINDING));
    crypto
        .expect_verification_key()
        .once()
        .returning(|_, _, _, _| Ok(OPERATION));
    crypto
        .expect_seal_flow_phone()
        .once()
        .returning(|_, _| Ok(EncryptedPhone::from_envelope(vec![3; 16])));
    crypto
        .expect_open_flow_phone()
        .once()
        .returning(|_, _| PhoneNumber::from_canonical("+989120000001"));
    let web = assemble(
        MockUnitOfWork::new(),
        MockAccountRepository::new(),
        MockOtpRepository::new(),
        MockSessionRepository::new(),
        MockOriginRepository::new(),
        MockRateLimiter::new(),
        MockClock::new(),
        MockIdGenerator::new(),
        crypto,
        MockIdentityAuditRepository::new(),
        MockAnalyticsRepository::new(),
        MockSmsSender::new(),
        MockSmsSender::new(),
    );
    let flow = web.browser_nonce().await.unwrap();
    assert_eq!(web.csrf_token(&flow).await.unwrap(), [22; 32]);
    assert_eq!(web.browser_binding(&flow, &flow).await.unwrap(), BINDING);
    let challenge: UserChallengeId = "019a53a0-0000-7000-8000-000000000054".parse().unwrap();
    assert_eq!(
        web.verification_key(BINDING, challenge, OPERATION, "123456")
            .await
            .unwrap(),
        OPERATION
    );
    let number = PhoneNumber::from_canonical("+989120000001").unwrap();
    let sealed = web.seal_flow_phone(BINDING, &number).await.unwrap();
    assert_eq!(web.open_flow_phone(BINDING, &sealed).await.unwrap(), number);
}

fn live_account(state: AccountState, generation: u64) -> AccountRecord {
    AccountRecord {
        id: account_id(),
        phone: identity::ports::PhoneRecord {
            digest: PHONE,
            encrypted: EncryptedPhone::from_envelope(vec![7; 64]),
        },
        state,
        generation,
        phone_version: 4,
        version: 9,
        preferences: Preferences {
            locale: Locale::Fa,
            theme: Theme::Dark,
        },
    }
}

fn valid_session(generation: u64, revoked_at: Option<OffsetDateTime>) -> SessionRecord {
    SessionRecord {
        id: session_id(),
        account: account_id(),
        digest: SESSION,
        generation,
        issued_at: NOW,
        expires_at: NOW + Duration::days(30),
        revoked_at,
    }
}

#[tokio::test]
async fn check_origin_accepts_only_a_live_matching_browser_claim() {
    let claims = OriginClaims {
        origin: OPERATION,
        browser: BINDING,
        expires_at: NOW + Duration::minutes(10),
    };
    let mut ok = MockIdentityCrypto::new();
    ok.expect_verify_origin()
        .once()
        .returning(move |_| Ok(claims));
    let mut clock = MockClock::new();
    clock.expect_now().once().returning(|| Ok(NOW));
    let web = services_with(ok, clock);
    let reference = SignedOrigin::from_envelope(vec![1; 4]);
    web.check_origin(BINDING, &reference).await.unwrap();

    let mut foreign = MockIdentityCrypto::new();
    foreign
        .expect_verify_origin()
        .once()
        .returning(move |_| Ok(claims));
    let mut clock = MockClock::new();
    clock.expect_now().never();
    let web = services_with(foreign, clock);
    let error = web
        .check_origin(OTHER_BINDING, &reference)
        .await
        .unwrap_err();
    assert_eq!(error.code(), ErrorCode::AuthenticationRequired);

    let mut expired = MockIdentityCrypto::new();
    expired
        .expect_verify_origin()
        .once()
        .returning(move |_| Ok(claims));
    let mut clock = MockClock::new();
    clock
        .expect_now()
        .once()
        .returning(|| Ok(NOW + Duration::minutes(10)));
    let web = services_with(expired, clock);
    assert_eq!(
        web.check_origin(BINDING, &reference)
            .await
            .unwrap_err()
            .code(),
        ErrorCode::AuthenticationRequired
    );
}

fn services_with(crypto: MockIdentityCrypto, clock: MockClock) -> IdentityServices {
    assemble(
        MockUnitOfWork::new(),
        MockAccountRepository::new(),
        MockOtpRepository::new(),
        MockSessionRepository::new(),
        MockOriginRepository::new(),
        MockRateLimiter::new(),
        clock,
        MockIdGenerator::new(),
        crypto,
        MockIdentityAuditRepository::new(),
        MockAnalyticsRepository::new(),
        MockSmsSender::new(),
        MockSmsSender::new(),
    )
}

#[tokio::test]
async fn retry_seconds_rounds_up_and_clamps_the_past() {
    let web = services();
    assert_eq!(
        web.retry_seconds(NOW - Duration::hours(1)).await.unwrap(),
        0
    );
    assert_eq!(
        web.retry_seconds(NOW + Duration::seconds(61))
            .await
            .unwrap(),
        61
    );
}

#[tokio::test]
async fn change_context_grants_only_a_fresh_active_generation() {
    let store = StoreId::new();
    let mut uow = MockUnitOfWork::new();
    uow.expect_begin()
        .once()
        .withf(|mode| *mode == TransactionMode::ReadOnly)
        .returning(move |mode| Ok(TxHandle::new(store, mode, ())));
    uow.expect_commit()
        .once()
        .withf(move |tx| tx.store_id() == store)
        .returning(|_| Ok(()));
    let mut crypto = MockIdentityCrypto::new();
    crypto
        .expect_digest_bearer()
        .once()
        .returning(|_| Ok(SESSION));
    let mut sessions = MockSessionRepository::new();
    sessions
        .expect_find_session()
        .once()
        .returning(move |_, _| Ok(Some(valid_session(2, None))));
    let mut accounts = MockAccountRepository::new();
    accounts
        .expect_lock_account()
        .once()
        .returning(move |_, _| Ok(Some(live_account(AccountState::Active, 2))));
    let mut clock = MockClock::new();
    clock.expect_now().once().returning(|| Ok(NOW));
    let web = assemble(
        uow,
        accounts,
        MockOtpRepository::new(),
        sessions,
        MockOriginRepository::new(),
        MockRateLimiter::new(),
        clock,
        MockIdGenerator::new(),
        crypto,
        MockIdentityAuditRepository::new(),
        MockAnalyticsRepository::new(),
        MockSmsSender::new(),
        MockSmsSender::new(),
    );
    let context = web
        .change_context(&Bearer::from_bytes([31; 32]))
        .await
        .unwrap()
        .expect("valid bearer grants context");
    assert_eq!(
        context,
        ChangeContext {
            account: account_id(),
            version: 9,
            phone_version: 4,
            phone: PHONE,
            locale: Locale::Fa,
            theme: Theme::Dark,
        }
    );
}

#[tokio::test]
#[expect(clippy::too_many_lines, reason = "one table drives every refusal arm")]
async fn change_context_refuses_without_granting() {
    for (label, session, account) in [
        (
            "no session",
            None::<SessionRecord>,
            Some(live_account(AccountState::Active, 1)),
        ),
        (
            "no account",
            Some(valid_session(1, None)),
            None::<AccountRecord>,
        ),
        (
            "revoked",
            Some(valid_session(1, Some(NOW))),
            Some(live_account(AccountState::Active, 1)),
        ),
        (
            "expired",
            Some(SessionRecord {
                expires_at: NOW,
                ..valid_session(1, None)
            }),
            Some(live_account(AccountState::Active, 1)),
        ),
        (
            "future issue",
            Some(SessionRecord {
                issued_at: NOW + Duration::MINUTE,
                ..valid_session(1, None)
            }),
            Some(live_account(AccountState::Active, 1)),
        ),
        (
            "pending deletion",
            Some(valid_session(1, None)),
            Some(live_account(
                AccountState::PendingDeletion(deletion_id()),
                1,
            )),
        ),
        (
            "generation churn",
            Some(valid_session(1, None)),
            Some(live_account(AccountState::Active, 2)),
        ),
    ] {
        let store = StoreId::new();
        let mut uow = MockUnitOfWork::new();
        uow.expect_begin()
            .once()
            .returning(move |mode| Ok(TxHandle::new(store, mode, ())));
        uow.expect_commit().once().returning(|_| Ok(()));
        let mut crypto = MockIdentityCrypto::new();
        crypto
            .expect_digest_bearer()
            .once()
            .returning(|_| Ok(SESSION));
        let (has_session, has_account) = (session.is_some(), account.is_some());
        let mut sessions = MockSessionRepository::new();
        sessions
            .expect_find_session()
            .once()
            .returning(move |_, _| Ok(session.clone()));
        let mut accounts = MockAccountRepository::new();
        if has_session {
            let present = account.clone();
            accounts
                .expect_lock_account()
                .once()
                .returning(move |_, _| Ok(present.clone()));
        } else {
            accounts.expect_lock_account().never();
        }
        let mut clock = MockClock::new();
        if has_session && has_account {
            clock.expect_now().once().returning(|| Ok(NOW));
        } else {
            clock.expect_now().never();
        }
        let web = assemble(
            uow,
            accounts,
            MockOtpRepository::new(),
            sessions,
            MockOriginRepository::new(),
            MockRateLimiter::new(),
            clock,
            MockIdGenerator::new(),
            crypto,
            MockIdentityAuditRepository::new(),
            MockAnalyticsRepository::new(),
            MockSmsSender::new(),
            MockSmsSender::new(),
        );
        assert!(
            web.change_context(&Bearer::from_bytes([32; 32]))
                .await
                .unwrap()
                .is_none(),
            "{label} must not grant"
        );
    }
}

#[tokio::test]
async fn support_context_locks_then_rolls_back_the_live_lookup() {
    let store = StoreId::new();
    for (state, expect_some) in [
        (AccountState::Active, true),
        (AccountState::PendingDeletion(deletion_id()), false),
        (AccountState::Blocked, false),
    ] {
        let mut uow = MockUnitOfWork::new();
        uow.expect_begin()
            .once()
            .withf(|mode| *mode == TransactionMode::ReadWrite)
            .returning(move |mode| Ok(TxHandle::new(store, mode, ())));
        uow.expect_commit().never();
        uow.expect_rollback().once().returning(|_| Ok(()));
        let mut crypto = MockIdentityCrypto::new();
        crypto
            .expect_lookup_digest()
            .once()
            .returning(|_| Ok(PHONE));
        let mut accounts = MockAccountRepository::new();
        accounts
            .expect_lock_phone()
            .once()
            .returning(move |_, digest| {
                assert_eq!(digest, PHONE);
                Ok(Some(live_account(state, 1)))
            });
        let web = assemble(
            uow,
            accounts,
            MockOtpRepository::new(),
            MockSessionRepository::new(),
            MockOriginRepository::new(),
            MockRateLimiter::new(),
            MockClock::new(),
            MockIdGenerator::new(),
            crypto,
            MockIdentityAuditRepository::new(),
            MockAnalyticsRepository::new(),
            MockSmsSender::new(),
            MockSmsSender::new(),
        );
        let found = web.support_context("09120001101").await.unwrap();
        assert_eq!(found, expect_some.then(|| (account_id(), 4, PHONE)));
    }
    // An invalid declared number never opens a transaction.
    let mut uow = MockUnitOfWork::new();
    uow.expect_begin().never();
    let web = assemble(
        uow,
        MockAccountRepository::new(),
        MockOtpRepository::new(),
        MockSessionRepository::new(),
        MockOriginRepository::new(),
        MockRateLimiter::new(),
        MockClock::new(),
        MockIdGenerator::new(),
        MockIdentityCrypto::new(),
        MockIdentityAuditRepository::new(),
        MockAnalyticsRepository::new(),
        MockSmsSender::new(),
        MockSmsSender::new(),
    );
    let error = web.support_context("0912").await.unwrap_err();
    assert_eq!(error.code(), ErrorCode::InvalidValue);
}

#[test]
fn derived_event_keys_tag_dispatch_slots_and_never_collide() {
    let primary = derive_event_key(&OPERATION, DISPATCH_PRIMARY);
    let secondary = derive_event_key(&OPERATION, DISPATCH_SECONDARY);
    assert_ne!(primary, OPERATION);
    assert_ne!(primary, secondary);
    // Only the tagged byte differs; the operation base stays recoverable.
    assert_eq!(&primary.as_bytes()[1..], &OPERATION.as_bytes()[1..]);
    assert_eq!(
        primary.as_bytes()[0],
        OPERATION.as_bytes()[0] ^ DISPATCH_PRIMARY
    );
}

#[test]
fn analytics_origin_categories_cover_every_intent() {
    use identity::domain::origin::{AccountSection, Intent, ItemRef, SavedItem, TryOnTarget};
    let item = ItemRef::new([8; 16]);
    for (intent, category) in [
        (
            Intent::Account(AccountSection::Account),
            identity::ports::OriginCategory::AccountAccess,
        ),
        (
            Intent::TryOn {
                style: item,
                garment: item,
                target: TryOnTarget::ExistingPhoto(item),
                paid: true,
            },
            identity::ports::OriginCategory::TryOn,
        ),
        (
            Intent::SetAside(item),
            identity::ports::OriginCategory::SetAside,
        ),
        (
            Intent::PermanentPhoto(item),
            identity::ports::OriginCategory::PermanentPhoto,
        ),
        (
            Intent::Saved(SavedItem::Model(item)),
            identity::ports::OriginCategory::Saved,
        ),
        (
            Intent::Ring {
                model: item,
                styles: vec![item],
            },
            identity::ports::OriginCategory::RingModel,
        ),
        (
            Intent::Sample {
                sample: item,
                assembly: item,
                styles: vec![item],
                images: vec![item],
            },
            identity::ports::OriginCategory::Sample,
        ),
        (
            Intent::CreateProject,
            identity::ports::OriginCategory::CreateProject,
        ),
    ] {
        assert_eq!(identity::ports::OriginCategory::from(&intent), category);
    }
    // The failure vocabulary is closed; the Debug rendering names no material.
    let event = AnalyticsEvent::AuthCodeFailed {
        provider: ProviderSlot::Primary,
        reason: AuthFailure::Unknown,
    };
    let rendered = format!("{event:?}");
    assert!(rendered.contains("Unknown"));
}
