//! Shared fake and PostgreSQL assertions for identity records.

use std::num::NonZeroU32;

use identity::ports::{
    AccountRecord, AccountRepository, AccountState, BindingDigest, ChallengeRecord, ChallengeState,
    ChangeProof, ChangeProofId, ChangeScope, DispatchState, DueDeletion, EncryptedPhone,
    FrozenDeletion, OperationKey, OtpBinding, OtpDigest, OtpRepository, PhoneDigest, PhoneRecord,
    Preferences, ProviderSlot, ReviewReason, ReviewedApproval, ReviewedApprovalId, SessionDigest,
    SessionRecord, SessionRepository, SubmissionOutcome, Tokens,
};
use kernel::{
    error::{DomainError, ErrorCode},
    ids::AccountId,
    locale::{Locale, Theme},
    ports::unit_of_work::{TransactionMode, TxHandle, UnitOfWork},
};
use time::{Duration, OffsetDateTime};

pub(super) const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

pub(super) fn id(index: u8) -> String {
    format!("019a53a0-0000-7000-8000-0000000000{index:02x}")
}

pub(super) async fn write(uow: &impl UnitOfWork) -> TxHandle {
    uow.begin(TransactionMode::ReadWrite).await.unwrap()
}

pub(super) async fn read(uow: &impl UnitOfWork) -> TxHandle {
    uow.begin(TransactionMode::ReadOnly).await.unwrap()
}

pub(super) fn refused<T: std::fmt::Debug>(result: Result<T, DomainError>, code: ErrorCode) {
    assert_eq!(result.expect_err("operation must refuse").code(), code);
}

fn phone(index: u8) -> PhoneRecord {
    PhoneRecord {
        digest: PhoneDigest::new([index; 32]),
        encrypted: EncryptedPhone::from_envelope(vec![index; 64]),
    }
}

fn account(index: u8) -> AccountRecord {
    AccountRecord {
        id: id(index).parse().unwrap(),
        phone: phone(index),
        state: AccountState::Active,
        generation: 0,
        phone_version: 0,
        version: 0,
        preferences: Preferences {
            locale: Locale::Fa,
            theme: Theme::System,
        },
    }
}

fn deletion(index: u8, account: AccountId, accepted_at: OffsetDateTime) -> FrozenDeletion {
    FrozenDeletion {
        id: id(index).parse().unwrap(),
        account,
        operation: OperationKey::new([index; 32]),
        accepted_at,
        deadline: accepted_at + Duration::days(30),
        setting: id(index).parse().unwrap(),
        disclosed: Tokens(0),
    }
}

async fn resolve(
    uow: &impl UnitOfWork,
    repo: &impl AccountRepository,
    candidate: &AccountRecord,
) -> AccountRecord {
    let mut tx = write(uow).await;
    let result = repo
        .resolve_verified_phone(&mut tx, candidate)
        .await
        .unwrap();
    uow.commit(tx).await.unwrap();
    result
}

/// Run the same account assertions against each backend.
///
/// `set_restricted` creates a fixture state via each runner's privileged test setup,
/// since voluntary lifecycle APIs cannot establish a staff block or deactivation.
///
/// # Panics
/// Panics when an account invariant is violated or fixture setup fails.
#[expect(
    clippy::too_many_lines,
    reason = "one ordered lifecycle on the same account and store"
)]
pub async fn account_repository_contract<U, A, S, F>(
    uow: &U,
    foreign: &U,
    repo: &A,
    set_restricted: S,
) where
    U: UnitOfWork,
    A: AccountRepository,
    S: Fn(AccountId, AccountState) -> F,
    F: Future<Output = ()>,
{
    let a = account(1);
    let duplicate = AccountRecord {
        phone: a.phone.clone(),
        ..account(2)
    };
    let mut ro = read(uow).await;
    refused(
        repo.resolve_verified_phone(&mut ro, &a).await,
        ErrorCode::ReadOnlyTransaction,
    );
    uow.rollback(ro).await.unwrap();
    let mut wrong = write(foreign).await;
    refused(
        repo.lock_account(&mut wrong, a.id).await,
        ErrorCode::ForeignTransactionHandle,
    );
    refused(
        repo.resolve_verified_phone(&mut wrong, &a).await,
        ErrorCode::ForeignTransactionHandle,
    );
    foreign.rollback(wrong).await.unwrap();

    let mut tx = write(uow).await;
    repo.resolve_verified_phone(&mut tx, &a).await.unwrap();
    assert_eq!(
        repo.lock_phone(&mut tx, a.phone.digest).await.unwrap(),
        Some(a.clone())
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    assert!(
        repo.lock_phone(&mut tx, a.phone.digest)
            .await
            .unwrap()
            .is_none()
    );
    uow.rollback(tx).await.unwrap();

    let (winner, other) = tokio::join!(resolve(uow, repo, &a), resolve(uow, repo, &duplicate));
    assert_eq!(
        winner, other,
        "competing first resolution returns one account"
    );
    let b = resolve(uow, repo, &account(3)).await;
    let preferences = Preferences {
        locale: Locale::En,
        theme: Theme::Dark,
    };
    let mut tx = write(uow).await;
    repo.update_preferences(&mut tx, winner.id, winner.version, preferences)
        .await
        .unwrap();
    let updated = repo
        .lock_account(&mut tx, winner.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(updated.preferences, preferences);
    assert!(updated.version > winner.version);
    uow.commit(tx).await.unwrap();
    let mut tx = write(uow).await;
    assert!(
        repo.update_preferences(&mut tx, winner.id, winner.version, winner.preferences)
            .await
            .is_err()
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    assert!(
        repo.rebind_phone(&mut tx, b.id, b.phone_version, &winner.phone)
            .await
            .is_err()
    );
    uow.rollback(tx).await.unwrap();

    let request = deletion(1, winner.id, NOW);
    let mut tx = write(uow).await;
    repo.freeze_deletion(&mut tx, &request, updated.version)
        .await
        .unwrap();
    let pending = repo
        .lock_account(&mut tx, winner.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pending.state, AccountState::PendingDeletion(request.id));
    assert!(pending.generation > updated.generation);
    uow.commit(tx).await.unwrap();
    let mut tx = write(uow).await;
    assert!(
        repo.resolve_verified_phone(&mut tx, &duplicate)
            .await
            .is_err()
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    assert!(
        repo.rebind_phone(&mut tx, b.id, b.phone_version, &winner.phone)
            .await
            .is_err()
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    let changed_terms = FrozenDeletion {
        deadline: NOW + Duration::days(14),
        ..request.clone()
    };
    assert!(
        repo.freeze_deletion(&mut tx, &changed_terms, pending.version)
            .await
            .is_err()
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    assert_eq!(
        repo.lock_pending_deletion(&mut tx, request.id)
            .await
            .unwrap(),
        Some(request.clone())
    );
    let limit = NonZeroU32::MIN;
    let due = DueDeletion {
        deadline: request.deadline,
        request: request.id,
    };
    assert!(
        repo.scan_due(
            &mut tx,
            None,
            request.deadline - Duration::microseconds(1),
            limit
        )
        .await
        .unwrap()
        .is_empty()
    );
    assert_eq!(
        repo.scan_due(&mut tx, None, request.deadline, limit)
            .await
            .unwrap(),
        [due]
    );
    assert!(
        repo.scan_due(&mut tx, Some(due), request.deadline, limit)
            .await
            .unwrap()
            .is_empty()
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    assert!(
        repo.restore_account(&mut tx, request.id, request.deadline)
            .await
            .is_err()
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    assert!(
        repo.scrub_identity(&mut tx, request.id, request.deadline)
            .await
            .unwrap()
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    assert_eq!(
        repo.lock_pending_deletion(&mut tx, request.id)
            .await
            .unwrap(),
        Some(request.clone())
    );
    assert!(
        repo.scrub_identity(&mut tx, request.id, request.deadline)
            .await
            .unwrap()
    );
    uow.commit(tx).await.unwrap();
    let mut tx = write(uow).await;
    assert!(
        !repo
            .scrub_identity(&mut tx, request.id, request.deadline)
            .await
            .unwrap()
    );
    assert!(
        repo.lock_phone(&mut tx, winner.phone.digest)
            .await
            .unwrap()
            .is_none()
    );
    uow.commit(tx).await.unwrap();
    let replacement = AccountRecord {
        phone: winner.phone.clone(),
        ..account(4)
    };
    assert_eq!(resolve(uow, repo, &replacement).await, replacement);
    let mut tx = write(uow).await;
    assert!(
        !repo
            .scrub_identity(&mut tx, request.id, request.deadline)
            .await
            .unwrap()
    );
    assert_eq!(
        repo.lock_phone(&mut tx, winner.phone.digest).await.unwrap(),
        Some(replacement)
    );
    uow.commit(tx).await.unwrap();

    for (index, state) in [(5, AccountState::Blocked), (6, AccountState::Deactivated)] {
        let restricted = resolve(uow, repo, &account(index)).await;
        set_restricted(restricted.id, state).await;
        let mut tx = write(uow).await;
        assert_eq!(
            repo.lock_account(&mut tx, restricted.id)
                .await
                .unwrap()
                .unwrap()
                .state,
            state
        );
        assert!(
            repo.resolve_verified_phone(&mut tx, &restricted)
                .await
                .is_err()
        );
        uow.rollback(tx).await.unwrap();
    }
}

fn challenge(index: u8, issue_at: OffsetDateTime) -> ChallengeRecord {
    ChallengeRecord {
        id: id(index).parse().unwrap(),
        phone: phone(1).digest,
        browser: BindingDigest::new([1; 32]),
        binding: OtpBinding::SignIn,
        digest: OtpDigest::new([index; 32]),
        expires_at: issue_at + Duration::minutes(2),
        resend_at: issue_at + Duration::seconds(20),
        attempts_left: 3,
        state: ChallengeState::Pending,
        operation: OperationKey::new([index; 32]),
    }
}

async fn consume(
    uow: &impl UnitOfWork,
    repo: &impl OtpRepository,
    record: &ChallengeRecord,
    at: OffsetDateTime,
) -> bool {
    let mut tx = write(uow).await;
    if repo
        .consume_challenge(&mut tx, record.id, record.browser, &record.binding, at)
        .await
        .is_ok()
    {
        uow.commit(tx).await.unwrap();
        true
    } else {
        uow.rollback(tx).await.unwrap();
        false
    }
}

/// Run the same OTP and shared proof-consumption assertions against each backend.
///
/// # Panics
/// Panics when a challenge/approval invariant is violated or fixture setup fails.
#[expect(
    clippy::too_many_lines,
    reason = "one challenge lifecycle followed across transactions"
)]
pub async fn otp_repository_contract(
    uow: &impl UnitOfWork,
    foreign: &impl UnitOfWork,
    repo: &impl OtpRepository,
    accounts: &impl AccountRepository,
) {
    let initial = challenge(1, NOW);
    let preflight = |op| (op, initial.phone, initial.browser, initial.binding);
    let mut ro = read(uow).await;
    let (key, phone, browser, binding) = preflight(initial.operation);
    refused(
        repo.inspect_send(&mut ro, key, phone, browser, &binding)
            .await,
        ErrorCode::ReadOnlyTransaction,
    );
    refused(
        repo.issue_challenge(&mut ro, &initial, NOW).await,
        ErrorCode::ReadOnlyTransaction,
    );
    uow.rollback(ro).await.unwrap();
    let mut wrong = write(foreign).await;
    refused(
        repo.lock_challenge(&mut wrong, initial.id).await,
        ErrorCode::ForeignTransactionHandle,
    );
    refused(
        repo.issue_challenge(&mut wrong, &initial, NOW).await,
        ErrorCode::ForeignTransactionHandle,
    );
    foreign.rollback(wrong).await.unwrap();

    let mut tx = write(uow).await;
    assert_eq!(
        repo.inspect_send(&mut tx, key, phone, browser, &binding)
            .await
            .unwrap(),
        identity::ports::SendInspection::default()
    );
    assert_eq!(
        repo.issue_challenge(&mut tx, &initial, NOW).await.unwrap(),
        initial
    );
    assert_eq!(
        repo.inspect_send(&mut tx, key, phone, browser, &binding)
            .await
            .unwrap(),
        identity::ports::SendInspection::Existing(Box::new(initial.clone())),
    );
    assert_eq!(
        repo.inspect_send(
            &mut tx,
            OperationKey::new([44; 32]),
            phone,
            browser,
            &binding
        )
        .await
        .unwrap(),
        identity::ports::SendInspection::New {
            resend_at: Some(initial.resend_at)
        },
    );
    refused(
        repo.inspect_send(&mut tx, key, phone, BindingDigest::new([99; 32]), &binding)
            .await,
        ErrorCode::IdempotencyConflict,
    );
    assert_eq!(
        repo.lock_challenge(&mut tx, initial.id).await.unwrap(),
        Some(initial.clone())
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    assert!(
        repo.lock_challenge(&mut tx, initial.id)
            .await
            .unwrap()
            .is_none()
    );
    repo.issue_challenge(&mut tx, &initial, NOW).await.unwrap();
    assert!(
        repo.reserve_dispatch(&mut tx, initial.id, ProviderSlot::Primary, NOW)
            .await
            .unwrap()
    );
    assert!(
        !repo
            .reserve_dispatch(&mut tx, initial.id, ProviderSlot::Primary, NOW)
            .await
            .unwrap()
    );
    let attempt = OperationKey::new([71; 32]);
    repo.record_guess(&mut tx, initial.id, attempt, NOW)
        .await
        .unwrap();
    repo.record_guess(&mut tx, initial.id, attempt, NOW)
        .await
        .unwrap();
    let current = repo
        .lock_challenge(&mut tx, initial.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(current.attempts_left, initial.attempts_left - 1);
    assert_eq!(
        repo.issue_challenge(&mut tx, &initial, NOW).await.unwrap(),
        current
    );
    uow.commit(tx).await.unwrap();

    let next = challenge(2, initial.resend_at);
    let mut tx = write(uow).await;
    assert!(
        repo.issue_challenge(
            &mut tx,
            &next,
            initial.resend_at - Duration::microseconds(1)
        )
        .await
        .is_err()
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    repo.issue_challenge(&mut tx, &next, initial.resend_at)
        .await
        .unwrap();
    repo.record_dispatch(
        &mut tx,
        initial.id,
        ProviderSlot::Primary,
        SubmissionOutcome::Accepted,
    )
    .await
    .unwrap();
    assert_eq!(
        repo.dispatch_state(&mut tx, initial.id, ProviderSlot::Primary)
            .await
            .unwrap(),
        Some(DispatchState::Recorded(SubmissionOutcome::Accepted))
    );
    assert_eq!(
        repo.lock_challenge(&mut tx, initial.id)
            .await
            .unwrap()
            .unwrap()
            .state,
        ChallengeState::Superseded
    );
    uow.commit(tx).await.unwrap();
    assert!(!consume(uow, repo, &initial, next.resend_at).await);
    assert!(!consume(uow, repo, &next, next.expires_at).await);
    for (browser, binding) in [
        (BindingDigest::new([2; 32]), next.binding),
        (
            next.browser,
            OtpBinding::PendingRestore(id(1).parse().unwrap()),
        ),
    ] {
        let mut tx = write(uow).await;
        assert!(
            repo.consume_challenge(&mut tx, next.id, browser, &binding, next.resend_at)
                .await
                .is_err()
        );
        uow.rollback(tx).await.unwrap();
    }
    let at = next.expires_at - Duration::microseconds(1);
    let (first, second) =
        tokio::join!(consume(uow, repo, &next, at), consume(uow, repo, &next, at));
    assert_ne!(first, second, "one transaction consumes the challenge");

    reviewed_proof(uow, repo, accounts).await;
}

#[expect(
    clippy::too_many_lines,
    reason = "one pair of approval and proof records followed through rollback and use"
)]
async fn reviewed_proof(
    uow: &impl UnitOfWork,
    repo: &impl OtpRepository,
    accounts: &impl AccountRepository,
) {
    let a = resolve(uow, accounts, &account(1)).await;
    let scope = ChangeScope {
        account: a.id,
        phone_version: a.phone_version,
        phone: phone(3).digest,
        flow: OperationKey::new([8; 32]),
    };
    let case = OperationKey::new([9; 32]);
    let proof = ChangeProof {
        id: ChangeProofId::new([3; 32]),
        binding: OtpBinding::ReviewedReplacement { case, scope },
        expires_at: NOW + Duration::minutes(2),
        consumed_at: None,
    };
    let approval = ReviewedApproval {
        id: ReviewedApprovalId::new([5; 32]),
        case,
        reason: ReviewReason::LostNumber,
        actor: id(1).parse().unwrap(),
        proof: proof.id,
        scope,
        expires_at: proof.expires_at,
        consumed_at: None,
    };
    let duplicate = ReviewedApproval {
        id: ReviewedApprovalId::new([6; 32]),
        ..approval
    };
    let mut tx = write(uow).await;
    let otp = ChallengeRecord {
        phone: scope.phone,
        binding: proof.binding,
        ..challenge(3, NOW)
    };
    repo.issue_challenge(&mut tx, &otp, NOW).await.unwrap();
    repo.consume_challenge(&mut tx, otp.id, otp.browser, &proof.binding, NOW)
        .await
        .unwrap();
    repo.put_change_proof(&mut tx, &proof).await.unwrap();
    accounts.put_approval(&mut tx, &approval).await.unwrap();
    assert_eq!(
        repo.lock_change_proof(&mut tx, proof.id).await.unwrap(),
        Some(proof)
    );
    assert_eq!(
        accounts.lock_approval(&mut tx, approval.id).await.unwrap(),
        Some(approval)
    );
    uow.commit(tx).await.unwrap();
    let mut tx = write(uow).await;
    // If the backend refuses a duplicate binding at approval time it is already safe.
    let duplicate_accepted = accounts.put_approval(&mut tx, &duplicate).await.is_ok();
    if duplicate_accepted {
        uow.commit(tx).await.unwrap();
    } else {
        uow.rollback(tx).await.unwrap();
    }
    for (binding, at) in [
        (OtpBinding::NewPhone(scope), NOW),
        (
            OtpBinding::ReviewedReplacement {
                case,
                scope: ChangeScope {
                    phone_version: scope.phone_version + 1,
                    ..scope
                },
            },
            NOW,
        ),
        (proof.binding, proof.expires_at),
    ] {
        let mut tx = write(uow).await;
        assert!(
            repo.consume_change_proof(&mut tx, proof.id, &binding, at)
                .await
                .is_err()
        );
        uow.rollback(tx).await.unwrap();
    }
    let mut tx = write(uow).await;
    assert!(
        accounts
            .consume_approval(&mut tx, approval.id, approval.expires_at)
            .await
            .is_err()
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    accounts
        .consume_approval(&mut tx, approval.id, NOW)
        .await
        .unwrap();
    repo.consume_change_proof(&mut tx, proof.id, &proof.binding, NOW)
        .await
        .unwrap();
    uow.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    accounts
        .consume_approval(&mut tx, approval.id, NOW)
        .await
        .unwrap();
    repo.consume_change_proof(&mut tx, proof.id, &proof.binding, NOW)
        .await
        .unwrap();
    uow.commit(tx).await.unwrap();
    let mut tx = write(uow).await;
    assert!(
        accounts
            .consume_approval(&mut tx, approval.id, NOW)
            .await
            .is_err()
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    if duplicate_accepted {
        // Even if approval consumption can stage, it cannot commit a second rebind:
        // the same transaction must also spend the proof, which is now consumed.
        let _ = accounts.consume_approval(&mut tx, duplicate.id, NOW).await;
    }
    assert!(
        repo.consume_change_proof(&mut tx, proof.id, &proof.binding, NOW)
            .await
            .is_err()
    );
    uow.rollback(tx).await.unwrap();
}

/// Verify the stored operands used by the guard (account state/epoch and session
/// expiry); the application-level guard itself has separate service drivers.
///
/// # Panics
/// Panics when session persistence violates its contract or fixture setup fails.
#[expect(
    clippy::too_many_lines,
    reason = "the same sessions are followed through sign-out, deletion and restoration"
)]
pub async fn identity_session_repository_contract(
    uow: &impl UnitOfWork,
    foreign: &impl UnitOfWork,
    sessions: &impl SessionRepository,
    accounts: &impl AccountRepository,
) {
    let a = resolve(uow, accounts, &account(1)).await;
    let a_session = SessionRecord {
        id: id(1).parse().unwrap(),
        account: a.id,
        digest: SessionDigest::new([1; 32]),
        generation: a.generation,
        issued_at: NOW,
        expires_at: NOW + Duration::days(40),
        revoked_at: None,
    };
    let b_session = SessionRecord {
        id: id(2).parse().unwrap(),
        digest: SessionDigest::new([2; 32]),
        ..a_session.clone()
    };
    let mut ro = read(uow).await;
    refused(
        sessions.insert_session(&mut ro, &a_session).await,
        ErrorCode::ReadOnlyTransaction,
    );
    uow.rollback(ro).await.unwrap();
    let mut wrong = write(foreign).await;
    refused(
        sessions.find_session(&mut wrong, a_session.digest).await,
        ErrorCode::ForeignTransactionHandle,
    );
    refused(
        sessions.insert_session(&mut wrong, &a_session).await,
        ErrorCode::ForeignTransactionHandle,
    );
    foreign.rollback(wrong).await.unwrap();

    let mut tx = write(uow).await;
    sessions.insert_session(&mut tx, &a_session).await.unwrap();
    assert_eq!(
        sessions
            .find_session(&mut tx, a_session.digest)
            .await
            .unwrap(),
        Some(a_session.clone())
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = read(uow).await;
    assert!(
        sessions
            .find_session(&mut tx, a_session.digest)
            .await
            .unwrap()
            .is_none()
    );
    uow.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    sessions.insert_session(&mut tx, &a_session).await.unwrap();
    sessions.insert_session(&mut tx, &b_session).await.unwrap();
    assert_eq!(
        sessions
            .find_session(&mut tx, a_session.digest)
            .await
            .unwrap(),
        Some(a_session.clone())
    );
    uow.commit(tx).await.unwrap();

    let mut tx = write(uow).await;
    let duplicate = SessionRecord {
        id: id(3).parse().unwrap(),
        ..b_session.clone()
    };
    assert!(sessions.insert_session(&mut tx, &duplicate).await.is_err());
    uow.rollback(tx).await.unwrap();
    let mut tx = write(uow).await;
    let signed_out_at = NOW + Duration::hours(1);
    sessions
        .revoke_session(&mut tx, a_session.id, signed_out_at)
        .await
        .unwrap();
    assert_ne!(
        sessions
            .find_session(&mut tx, a_session.digest)
            .await
            .unwrap(),
        Some(a_session)
    );
    let stored = sessions
        .find_session(&mut tx, b_session.digest)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored, b_session);
    assert_eq!(stored.expires_at, NOW + Duration::days(40));
    let request = deletion(1, a.id, signed_out_at);
    accounts
        .freeze_deletion(&mut tx, &request, a.version)
        .await
        .unwrap();
    sessions
        .invalidate_sessions(&mut tx, a.id, signed_out_at)
        .await
        .unwrap();
    let pending = accounts.lock_account(&mut tx, a.id).await.unwrap().unwrap();
    assert_ne!(pending.generation, b_session.generation);
    uow.commit(tx).await.unwrap();

    let mut tx = write(uow).await;
    let day29 = request.accepted_at + Duration::days(29);
    let restored = accounts
        .restore_account(&mut tx, request.id, day29)
        .await
        .unwrap();
    assert_eq!(restored.id, a.id);
    assert_eq!(restored.state, AccountState::Active);
    assert_eq!(restored.generation, pending.generation);
    let fresh = SessionRecord {
        id: id(4).parse().unwrap(),
        digest: SessionDigest::new([4; 32]),
        generation: restored.generation,
        issued_at: day29,
        ..b_session.clone()
    };
    sessions.insert_session(&mut tx, &fresh).await.unwrap();
    uow.commit(tx).await.unwrap();
    let mut tx = read(uow).await;
    let old = sessions
        .find_session(&mut tx, b_session.digest)
        .await
        .unwrap();
    if let Some(old) = old {
        assert_eq!(old.generation, b_session.generation);
        assert_eq!(old.expires_at, b_session.expires_at);
        assert!(old.expires_at > day29);
        assert_ne!(old.generation, restored.generation);
        assert!(old.revoked_at.is_some());
    }
    assert_eq!(
        sessions.find_session(&mut tx, fresh.digest).await.unwrap(),
        Some(fresh)
    );
    uow.rollback(tx).await.unwrap();
}
