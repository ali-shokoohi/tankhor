//! Shared controls assertions against the fake and the restricted database adapter.

use std::{future::Future, num::NonZeroU32};

use identity::ports::{
    AnalyticsEvent, AnalyticsRepository, BindingDigest, IdentityAuditEvent,
    IdentityAuditRepository, NetworkRateKey, OperationKey, OriginDisposition, OriginRecord,
    OriginRepository, PhoneDigest, PhoneRateKey, ProviderSlot, RateCharge, RateDecision,
    RateLimiter, RatePolicy, RatePurpose, ResumeAuthority, ReviewReason,
};
use kernel::{error::ErrorCode, ports::unit_of_work::UnitOfWork};
use time::Duration;

use super::identity_records::{NOW, id, read, refused, write};

/// # Panics
/// Panics if an origin transition violates its contract or fixture setup fails.
#[expect(
    clippy::too_many_lines,
    reason = "one origin is followed across rollback and competing dispositions"
)]
pub async fn origin_repository_contract(
    uow: &impl UnitOfWork,
    foreign: &impl UnitOfWork,
    repo: &impl OriginRepository,
) {
    let origin = OriginRecord {
        key: OperationKey::new([1; 32]),
        browser: BindingDigest::new([2; 32]),
        expires_at: NOW + Duration::minutes(1),
        selection: vec![4, 5, 6],
    };
    let authority = ResumeAuthority {
        account: id(20).parse().unwrap(),
        challenge: id(21).parse().unwrap(),
        operation: OperationKey::new([20; 32]),
    };
    let stranger = BindingDigest::new([3; 32]);
    let mut tx = read(uow).await;
    refused(
        repo.put_origin(&mut tx, &origin).await,
        ErrorCode::ReadOnlyTransaction,
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(foreign).await;
    refused(
        repo.put_origin(&mut tx, &origin).await,
        ErrorCode::ForeignTransactionHandle,
    );
    refused(
        repo.read_disposition(&mut tx, origin.key, origin.browser)
            .await,
        ErrorCode::ForeignTransactionHandle,
    );
    foreign.rollback(tx).await.unwrap();

    let mut tx = write(uow).await;
    repo.put_origin(&mut tx, &origin).await.unwrap();
    let staged = repo
        .take_origin(
            &mut tx,
            origin.key,
            origin.browser,
            OriginDisposition::Resume,
            NOW,
        )
        .await
        .unwrap();
    assert_eq!(staged.record, origin);
    repo.record_resume(&mut tx, origin.key, origin.browser, &authority)
        .await
        .unwrap();
    assert_eq!(
        repo.read_resume(&mut tx, origin.key, origin.browser)
            .await
            .unwrap(),
        Some(authority)
    );
    assert!(
        repo.record_resume(
            &mut tx,
            origin.key,
            origin.browser,
            &ResumeAuthority {
                operation: OperationKey::new([21; 32]),
                ..authority
            }
        )
        .await
        .is_err()
    );
    assert_eq!(
        repo.read_disposition(&mut tx, origin.key, origin.browser)
            .await
            .unwrap(),
        Some(staged)
    );
    uow.rollback(tx).await.unwrap();

    let mut tx = write(uow).await;
    assert_eq!(
        repo.read_resume(&mut tx, origin.key, origin.browser)
            .await
            .unwrap(),
        None
    );
    assert!(
        repo.take_origin(
            &mut tx,
            origin.key,
            origin.browser,
            OriginDisposition::Resume,
            NOW
        )
        .await
        .is_err()
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    repo.put_origin(&mut tx, &origin).await.unwrap();
    uow.commit(tx).await.unwrap();
    for (browser, now) in [(stranger, NOW), (origin.browser, origin.expires_at)] {
        let mut tx = write(uow).await;
        assert!(
            repo.take_origin(&mut tx, origin.key, browser, OriginDisposition::Resume, now)
                .await
                .is_err()
        );
        uow.rollback(tx).await.unwrap();
    }
    let key = origin.key;
    let browser = origin.browser;
    let compete = |disposition| async move {
        let mut tx = write(uow).await;
        let result = repo
            .take_origin(&mut tx, key, browser, disposition, NOW)
            .await;
        if result.is_ok() {
            uow.commit(tx).await.unwrap();
        } else {
            uow.rollback(tx).await.unwrap();
        }
        result
    };
    let (resume, cancel) = tokio::join!(
        compete(OriginDisposition::Resume),
        compete(OriginDisposition::Cancel)
    );
    assert_ne!(
        resume.is_ok(),
        cancel.is_ok(),
        "one write wins the disposition"
    );
    let winner = resume.or(cancel).unwrap();
    assert_eq!(winner.record, origin);
    let mut tx = write(uow).await;
    assert!(
        repo.take_origin(&mut tx, origin.key, origin.browser, winner.disposition, NOW)
            .await
            .is_err()
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = read(uow).await;
    assert_eq!(
        repo.read_disposition(&mut tx, origin.key, origin.browser)
            .await
            .unwrap(),
        Some(winner)
    );
    assert!(!matches!(
        repo.read_disposition(&mut tx, origin.key, stranger).await,
        Ok(Some(_))
    ));
    uow.rollback(tx).await.unwrap();

    let mut tx = write(uow).await;
    let bound = OriginRecord {
        key: OperationKey::new([23; 32]),
        ..origin
    };
    repo.put_origin(&mut tx, &bound).await.unwrap();
    assert!(
        repo.record_resume(&mut tx, bound.key, bound.browser, &authority)
            .await
            .is_err()
    );
    repo.take_origin(
        &mut tx,
        bound.key,
        bound.browser,
        OriginDisposition::Resume,
        NOW,
    )
    .await
    .unwrap();
    repo.record_resume(&mut tx, bound.key, bound.browser, &authority)
        .await
        .unwrap();
    uow.commit(tx).await.unwrap();
    let mut tx = read(uow).await;
    assert_eq!(
        repo.read_resume(&mut tx, bound.key, bound.browser)
            .await
            .unwrap(),
        Some(authority)
    );
    assert_eq!(
        repo.read_resume(&mut tx, bound.key, stranger)
            .await
            .unwrap(),
        None
    );
    uow.rollback(tx).await.unwrap();
}

/// # Panics
/// Panics if either rate scope violates its contract or fixture setup fails.
#[expect(
    clippy::too_many_lines,
    reason = "the same counters are observed through denial and window rollover"
)]
pub async fn identity_rate_limiter_contract(
    uow: &impl UnitOfWork,
    foreign: &impl UnitOfWork,
    repo: &impl RateLimiter,
) {
    let policy = RatePolicy {
        phone_limit: NonZeroU32::MIN,
        network_limit: NonZeroU32::MIN,
        window: Duration::minutes(1),
    };
    let start = RateCharge {
        subject: PhoneDigest::new([1; 32]),
        phone: PhoneRateKey::new([1; 32]),
        network: NetworkRateKey::new([1; 32]),
        purpose: RatePurpose::Send,
        now: NOW,
        policy,
    };
    let wait = RateDecision::WaitUntil(NOW + policy.window);
    let mut tx = read(uow).await;
    refused(
        repo.charge_pair(&mut tx, &start).await,
        ErrorCode::ReadOnlyTransaction,
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(foreign).await;
    refused(
        repo.charge_pair(&mut tx, &start).await,
        ErrorCode::ForeignTransactionHandle,
    );
    foreign.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    assert_eq!(
        repo.charge_pair(&mut tx, &start).await.unwrap(),
        RateDecision::Allowed
    );
    assert_eq!(repo.charge_pair(&mut tx, &start).await.unwrap(), wait);
    uow.rollback(tx).await.unwrap();

    let charge = |input: RateCharge| async move {
        let mut tx = write(uow).await;
        let decision = repo.charge_pair(&mut tx, &input).await.unwrap();
        uow.commit(tx).await.unwrap();
        decision
    };
    let (first, second) = tokio::join!(charge(start), charge(start));
    assert!(matches!(
        (first, second),
        (RateDecision::Allowed, RateDecision::WaitUntil(_))
            | (RateDecision::WaitUntil(_), RateDecision::Allowed)
    ));
    let new_network = RateCharge {
        network: NetworkRateKey::new([2; 32]),
        ..start
    };
    let new_phone = RateCharge {
        subject: PhoneDigest::new([2; 32]),
        phone: PhoneRateKey::new([2; 32]),
        ..start
    };
    assert_eq!(
        charge(new_network).await,
        wait,
        "phone denial charges the fresh network"
    );
    assert_eq!(
        charge(new_phone).await,
        wait,
        "network denial charges the fresh phone"
    );
    assert_eq!(
        charge(RateCharge {
            subject: PhoneDigest::new([3; 32]),
            phone: PhoneRateKey::new([3; 32]),
            ..new_network
        })
        .await,
        wait
    );
    assert_eq!(
        charge(RateCharge {
            network: NetworkRateKey::new([3; 32]),
            ..new_phone
        })
        .await,
        wait
    );
    assert_eq!(
        charge(RateCharge {
            purpose: RatePurpose::Verify,
            ..start
        })
        .await,
        RateDecision::Allowed
    );
    assert_eq!(
        charge(RateCharge {
            now: NOW + policy.window - Duration::seconds(1),
            ..start
        })
        .await,
        wait
    );
    assert_eq!(
        charge(RateCharge {
            now: NOW + policy.window,
            ..start
        })
        .await,
        RateDecision::Allowed
    );
}

/// # Panics
/// Panics if audit persistence violates its contract or fixture setup fails.
pub async fn identity_audit_repository_contract<F: Future<Output = Option<IdentityAuditEvent>>>(
    uow: &impl UnitOfWork,
    foreign: &impl UnitOfWork,
    repo: &impl IdentityAuditRepository,
    committed: impl Fn(OperationKey) -> F,
) {
    let key = OperationKey::new([1; 32]);
    let event = IdentityAuditEvent::AssistedPhoneChange {
        actor: id(2).parse().unwrap(),
        case: OperationKey::new([3; 32]),
        reason: ReviewReason::LostNumber,
        occurred_at: NOW,
    };
    let conflict = IdentityAuditEvent::AssistedPhoneChange {
        actor: id(4).parse().unwrap(),
        case: OperationKey::new([3; 32]),
        reason: ReviewReason::RecycledNumber,
        occurred_at: NOW,
    };
    let mut tx = read(uow).await;
    refused(
        repo.append(&mut tx, key, &event).await,
        ErrorCode::ReadOnlyTransaction,
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(foreign).await;
    refused(
        repo.append(&mut tx, key, &event).await,
        ErrorCode::ForeignTransactionHandle,
    );
    foreign.rollback(tx).await.unwrap();

    let mut tx = write(uow).await;
    repo.append(&mut tx, key, &event).await.unwrap();
    repo.append(&mut tx, key, &event).await.unwrap();
    assert!(repo.append(&mut tx, key, &conflict).await.is_err());
    uow.rollback(tx).await.unwrap();
    assert_eq!(committed(key).await, None);

    let append = |event: IdentityAuditEvent| async move {
        let mut tx = write(uow).await;
        let result = repo.append(&mut tx, key, &event).await;
        if result.is_ok() {
            uow.commit(tx).await.unwrap();
        } else {
            uow.rollback(tx).await.unwrap();
        }
        result
    };
    let (left, right) = tokio::join!(append(event.clone()), append(conflict.clone()));
    assert_ne!(left.is_ok(), right.is_ok());
    let (winner, loser) = if left.is_ok() {
        (event, conflict)
    } else {
        (conflict, event)
    };
    append(winner.clone()).await.unwrap();
    assert!(append(loser).await.is_err());
    assert_eq!(committed(key).await, Some(winner));
}

/// # Panics
/// Panics if analytics recording violates its contract or fixture setup fails.
pub async fn analytics_repository_contract<F: Future<Output = Option<AnalyticsEvent>>>(
    uow: &impl UnitOfWork,
    foreign: &impl UnitOfWork,
    repo: &impl AnalyticsRepository,
    committed: impl Fn(OperationKey) -> F,
) {
    let key = OperationKey::new([1; 32]);
    let event = AnalyticsEvent::AuthCodeSent {
        provider: ProviderSlot::Primary,
    };
    let conflict = AnalyticsEvent::AuthCodeSent {
        provider: ProviderSlot::Secondary,
    };
    let mut tx = read(uow).await;
    refused(
        repo.record(&mut tx, key, NOW, &event).await,
        ErrorCode::ReadOnlyTransaction,
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(foreign).await;
    refused(
        repo.record(&mut tx, key, NOW, &event).await,
        ErrorCode::ForeignTransactionHandle,
    );
    foreign.rollback(tx).await.unwrap();

    let mut tx = write(uow).await;
    repo.record(&mut tx, key, NOW, &event).await.unwrap();
    repo.record(&mut tx, key, NOW, &event).await.unwrap();
    assert!(repo.record(&mut tx, key, NOW, &conflict).await.is_err());
    uow.rollback(tx).await.unwrap();
    assert_eq!(committed(key).await, None);

    let append = |event: AnalyticsEvent| async move {
        let mut tx = write(uow).await;
        let result = repo.record(&mut tx, key, NOW, &event).await;
        if result.is_ok() {
            uow.commit(tx).await.unwrap();
        } else {
            uow.rollback(tx).await.unwrap();
        }
        result
    };
    let (left, right) = tokio::join!(append(event.clone()), append(conflict.clone()));
    assert_ne!(left.is_ok(), right.is_ok());
    let (winner, loser) = if left.is_ok() {
        (event, conflict)
    } else {
        (conflict, event)
    };
    append(winner.clone()).await.unwrap();
    assert!(append(loser).await.is_err());
    assert_eq!(committed(key).await, Some(winner.clone()));

    // Relay scan: a rolled-back record is never relayed, committed records arrive in
    // durable (occurred_at, event_key) order, and both the limit and the exclusive
    // cursor page that order without gaps or repeats.
    let key2 = OperationKey::new([2; 32]);
    let staged = AnalyticsEvent::AuthCodeSent {
        provider: ProviderSlot::Secondary,
    };
    let mut tx = write(uow).await;
    repo.record(&mut tx, key2, NOW, &staged).await.unwrap();
    uow.rollback(tx).await.unwrap();
    let mut tx = read(uow).await;
    let rows = repo
        .scan(&mut tx, None, NonZeroU32::new(10).unwrap())
        .await
        .unwrap();
    assert_eq!(
        rows.iter().map(|row| row.key).collect::<Vec<_>>(),
        vec![key],
        "a rolled-back analytics record must never reach the relay"
    );
    uow.rollback(tx).await.unwrap();

    let mut tx = write(uow).await;
    repo.record(&mut tx, key2, NOW, &staged).await.unwrap();
    uow.commit(tx).await.unwrap();
    let mut tx = read(uow).await;
    let rows = repo
        .scan(&mut tx, None, NonZeroU32::new(10).unwrap())
        .await
        .unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| (row.key, row.occurred_at, row.event.clone()))
            .collect::<Vec<_>>(),
        vec![(key, NOW, winner.clone()), (key2, NOW, staged.clone())],
        "the relay returns every committed fact in durable order with its timestamp"
    );
    let paged = repo.scan(&mut tx, None, NonZeroU32::MIN).await.unwrap();
    assert_eq!(paged.len(), 1);
    assert_eq!(paged[0].key, key);
    let cursor = repo
        .scan(&mut tx, Some((NOW, key)), NonZeroU32::MIN)
        .await
        .unwrap();
    assert_eq!(cursor.len(), 1);
    assert_eq!(cursor[0].key, key2);
    let drained = repo
        .scan(&mut tx, Some((NOW, key2)), NonZeroU32::new(10).unwrap())
        .await
        .unwrap();
    assert!(
        drained.is_empty(),
        "the cursor strictly advances past relayed facts"
    );
    uow.rollback(tx).await.unwrap();
}
