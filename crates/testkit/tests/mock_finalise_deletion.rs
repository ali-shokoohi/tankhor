use std::num::NonZeroU32;

use identity::{
    application::finalise_deletion::FinaliseDeletion,
    ports::{
        DueDeletion, FrozenDeletion, IdentityAuditEvent, MockAccountRepository,
        MockIdentityAuditRepository, OperationKey, Tokens,
    },
};
use kernel::ports::{
    clock::MockClock,
    unit_of_work::{MockUnitOfWork, StoreId, TransactionMode, TxHandle},
};
use time::{Duration, OffsetDateTime};

const DEADLINE: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

#[tokio::test]
async fn finalise_rechecks_locked_due_request() {
    let mut uow = MockUnitOfWork::new();
    let mut clock = MockClock::new();
    let mut accounts = MockAccountRepository::new();
    let audit = MockIdentityAuditRepository::new();
    let mut sequence = mockall::Sequence::new();
    let store = StoreId::new();
    let cursor = DueDeletion {
        deadline: DEADLINE - Duration::days(1),
        request: "019a53a0-0000-7000-8000-000000000030".parse().unwrap(),
    };
    let due = DueDeletion {
        deadline: DEADLINE,
        request: "019a53a0-0000-7000-8000-000000000031".parse().unwrap(),
    };
    let limit = NonZeroU32::new(1).unwrap();
    uow.expect_begin()
        .withf(|mode| *mode == TransactionMode::ReadOnly)
        .once()
        .in_sequence(&mut sequence)
        .returning(move |mode| Ok(TxHandle::new(store, mode, ())));
    clock
        .expect_now()
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(DEADLINE));
    accounts
        .expect_scan_due()
        .withf(move |_, after, at, count| {
            *after == Some(cursor) && *at == DEADLINE && *count == limit
        })
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(vec![due]));
    uow.expect_begin()
        .withf(|mode| *mode == TransactionMode::ReadWrite)
        .once()
        .in_sequence(&mut sequence)
        .returning(move |mode| Ok(TxHandle::new(store, mode, ())));
    accounts
        .expect_lock_pending_deletion()
        .withf(move |_, request| *request == due.request)
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(None));
    let service = FinaliseDeletion {
        uow: &uow,
        clock: &clock,
        accounts: &accounts,
        audit: &audit,
    };
    assert_eq!(service.scan(Some(cursor), limit).await.unwrap(), vec![due]);
    assert!(!service.finalise(due).await.unwrap());
}

#[tokio::test]
async fn scrub_appends_anonymous_disposition() {
    let mut uow = MockUnitOfWork::new();
    let mut clock = MockClock::new();
    let mut accounts = MockAccountRepository::new();
    let mut audit = MockIdentityAuditRepository::new();
    let mut sequence = mockall::Sequence::new();
    let store = StoreId::new();
    let due = DueDeletion {
        deadline: DEADLINE,
        request: "019a53a0-0000-7000-8000-000000000031".parse().unwrap(),
    };
    let original_operation = OperationKey::new([77; 32]);
    uow.expect_begin()
        .withf(|mode| *mode == TransactionMode::ReadWrite)
        .once()
        .in_sequence(&mut sequence)
        .returning(move |mode| Ok(TxHandle::new(store, mode, ())));
    accounts
        .expect_lock_pending_deletion()
        .withf(move |_, request| *request == due.request)
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(Some(FrozenDeletion {
            id: due.request,
            account: "019a53a0-0000-7000-8000-000000000032".parse().unwrap(),
            operation: original_operation,
            accepted_at: DEADLINE - Duration::days(30),
            deadline: DEADLINE,
            setting: "019a53a0-0000-7000-8000-000000000033".parse().unwrap(),
            disclosed: Tokens(120),
        })));
    clock
        .expect_now()
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(DEADLINE));
    accounts
        .expect_scrub_identity()
        .withf(move |_, request, at| *request == due.request && *at == DEADLINE)
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(true));
    audit
        .expect_append()
        .withf(move |_, key, event| {
            *key != original_operation
                && *event
                    == IdentityAuditEvent::IdentityErased {
                        request: due.request,
                        occurred_at: DEADLINE,
                    }
        })
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(()));
    uow.expect_commit()
        .once()
        .in_sequence(&mut sequence)
        .return_const(Ok(()));
    assert!(
        FinaliseDeletion {
            uow: &uow,
            clock: &clock,
            accounts: &accounts,
            audit: &audit
        }
        .finalise(due)
        .await
        .unwrap()
    );
}
