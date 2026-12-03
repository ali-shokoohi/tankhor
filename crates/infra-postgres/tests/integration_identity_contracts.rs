use identity::ports::{
    AccountRecord, AccountRepository, AccountState, AnalyticsEvent, EncryptedPhone, FrozenDeletion,
    IdentityAuditEvent, IdentityAuditRepository, OperationKey, PhoneDigest, PhoneRecord,
    Preferences, ProviderSlot, ReviewReason, Tokens,
};
use infra_postgres::{
    identity::{
        PostgresAccountRepository, PostgresAnalyticsRepository, PostgresIdentityAuditRepository,
        PostgresIdentityRateLimiter, PostgresIdentitySessionRepository, PostgresOriginRepository,
        PostgresOtpRepository,
    },
    unit_of_work::PostgresUnitOfWork,
};
use kernel::{
    ids::AccountId,
    locale::{Locale, Theme},
    ports::unit_of_work::{TransactionMode, UnitOfWork},
};
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use testkit::{
    contracts::{
        identity_controls::{
            analytics_repository_contract, identity_audit_repository_contract,
            identity_rate_limiter_contract, origin_repository_contract,
        },
        identity_records::{
            account_repository_contract, identity_session_repository_contract,
            otp_repository_contract,
        },
    },
    fixtures::database::FixtureDatabase,
};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

struct Fixture {
    database: FixtureDatabase,
    uow: PostgresUnitOfWork,
    observer: PostgresUnitOfWork,
}

impl Fixture {
    async fn new(pool: PgPoolOptions, options: PgConnectOptions) -> Self {
        let database = FixtureDatabase::connect(pool, options).await.unwrap();
        let uow = PostgresUnitOfWork::new(database.connect_runtime_pool(4).await.unwrap());
        uow.verify_restricted_runtime_role().await.unwrap();
        let observer = PostgresUnitOfWork::new(database.connect_runtime_pool(1).await.unwrap());
        Self {
            database,
            uow,
            observer,
        }
    }

    async fn close(self) {
        self.observer.close().await;
        self.uow.close().await;
        self.database.close().await;
    }
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn account_repository_contract_on_postgres(pool: PgPoolOptions, options: PgConnectOptions) {
    let f = Fixture::new(pool, options).await;
    let owner = f.database.admin_pool();
    account_repository_contract(
        &f.uow,
        &f.observer,
        &PostgresAccountRepository::new(f.uow.clone()),
        |id, state| async move {
            let state = match state {
                AccountState::Blocked => "blocked",
                AccountState::Deactivated => "deactivated",
                _ => panic!("fixture can only establish a restriction"),
            };
            assert_eq!(
                sqlx::query("UPDATE identity_accounts SET state=$1 WHERE id=$2")
                    .bind(state)
                    .bind(id.as_uuid())
                    .execute(owner)
                    .await
                    .unwrap()
                    .rows_affected(),
                1
            );
        },
    )
    .await;
    f.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn otp_repository_contract_on_postgres(pool: PgPoolOptions, options: PgConnectOptions) {
    let f = Fixture::new(pool, options).await;
    otp_repository_contract(
        &f.uow,
        &f.observer,
        &PostgresOtpRepository::new(f.uow.clone()),
        &PostgresAccountRepository::new(f.uow.clone()),
    )
    .await;
    f.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn identity_session_repository_contract_on_postgres(
    pool: PgPoolOptions,
    options: PgConnectOptions,
) {
    let f = Fixture::new(pool, options).await;
    identity_session_repository_contract(
        &f.uow,
        &f.observer,
        &PostgresIdentitySessionRepository::new(f.uow.clone()),
        &PostgresAccountRepository::new(f.uow.clone()),
    )
    .await;
    f.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn origin_repository_contract_on_postgres(pool: PgPoolOptions, options: PgConnectOptions) {
    let f = Fixture::new(pool, options).await;
    origin_repository_contract(
        &f.uow,
        &f.observer,
        &PostgresOriginRepository::new(f.uow.clone()),
    )
    .await;
    f.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn identity_rate_limiter_contract_on_postgres(
    pool: PgPoolOptions,
    options: PgConnectOptions,
) {
    let f = Fixture::new(pool, options).await;
    identity_rate_limiter_contract(
        &f.uow,
        &f.observer,
        &PostgresIdentityRateLimiter::new(f.uow.clone()),
    )
    .await;
    f.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn identity_audit_repository_contract_on_postgres(
    pool: PgPoolOptions,
    options: PgConnectOptions,
) {
    let f = Fixture::new(pool, options).await;
    let observer = f.observer.pool();
    identity_audit_repository_contract(&f.uow, &f.observer,
        &PostgresIdentityAuditRepository::new(f.uow.clone()), |key| async move {
            let (actor, case, reason, request, occurred_at) = sqlx::query_as::<_, (
                Option<Uuid>, Option<Vec<u8>>, Option<String>, Option<Uuid>, OffsetDateTime,
            )>("SELECT actor_id,case_key,reason,request_id,occurred_at FROM identity_audit WHERE event_key=$1")
                .bind(key.as_bytes().as_slice()).fetch_optional(observer).await.unwrap()?;
            Some(if let Some(request) = request {
                IdentityAuditEvent::IdentityErased { request: request.try_into().unwrap(), occurred_at }
            } else {
                IdentityAuditEvent::AssistedPhoneChange {
                    actor: actor.unwrap().try_into().unwrap(),
                    case: OperationKey::new(case.unwrap().try_into().unwrap()),
                    reason: match reason.as_deref() {
                        Some("lost_number") => ReviewReason::LostNumber,
                        Some("recycled_number") => ReviewReason::RecycledNumber,
                        _ => panic!("invalid persisted reason"),
                    },
                    occurred_at,
                }
            })
        }).await;
    f.close().await;
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn analytics_repository_contract_on_postgres(pool: PgPoolOptions, options: PgConnectOptions) {
    let f = Fixture::new(pool, options).await;
    let observer = f.observer.pool();
    analytics_repository_contract(
        &f.uow,
        &f.observer,
        &PostgresAnalyticsRepository::new(f.uow.clone()),
        |key| async move {
            let (name, provider) = sqlx::query_as::<_, (String, Option<String>)>(
                "SELECT event_name,provider FROM identity_analytics WHERE event_key=$1",
            )
            .bind(key.as_bytes().as_slice())
            .fetch_optional(observer)
            .await
            .unwrap()?;
            assert_eq!(
                name, "auth_code_sent",
                "only the contract's closed vocabulary persists"
            );
            Some(AnalyticsEvent::AuthCodeSent {
                provider: match provider.as_deref() {
                    Some("primary") => ProviderSlot::Primary,
                    Some("secondary") => ProviderSlot::Secondary,
                    _ => panic!("invalid persisted provider"),
                },
            })
        },
    )
    .await;
    f.close().await;
}

fn id(byte: u8) -> Uuid {
    format!("019a53a0-0000-7000-8000-0000000000{byte:02x}")
        .parse()
        .unwrap()
}

fn candidate(byte: u8) -> AccountRecord {
    AccountRecord {
        id: AccountId::try_new(id(byte)).unwrap(),
        phone: PhoneRecord {
            digest: PhoneDigest::new([byte; 32]),
            encrypted: EncryptedPhone::from_envelope(vec![byte; 64]),
        },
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

fn sqlstate(error: sqlx::Error, expected: &str) {
    let error = error
        .into_database_error()
        .expect("expected PostgreSQL rejection");
    assert_eq!(error.code().as_deref(), Some(expected));
}

async fn account_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM identity_accounts")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]
async fn identity_schema_enforces_runtime_grants_uniqueness_and_immutable_deadline(
    pool: PgPoolOptions,
    options: PgConnectOptions,
) {
    let f = Fixture::new(pool, options).await;
    let observer = f.observer.pool();
    let accounts = PostgresAccountRepository::new(f.uow.clone());
    let audit = PostgresIdentityAuditRepository::new(f.uow.clone());
    let first = candidate(1);
    let second = candidate(2);
    let now = OffsetDateTime::UNIX_EPOCH;
    let request = FrozenDeletion {
        id: id(3).try_into().unwrap(),
        account: first.id,
        operation: OperationKey::new([3; 32]),
        accepted_at: now,
        deadline: now + Duration::days(30),
        setting: id(4).try_into().unwrap(),
        disclosed: Tokens(0),
    };

    let mut tx = f.uow.begin(TransactionMode::ReadWrite).await.unwrap();
    accounts
        .resolve_verified_phone(&mut tx, &first)
        .await
        .unwrap();
    accounts
        .resolve_verified_phone(&mut tx, &second)
        .await
        .unwrap();
    assert_eq!(account_count(observer).await, 0);
    f.uow.commit(tx).await.unwrap();
    assert_eq!(account_count(observer).await, 2);

    let mut tx = f.uow.begin(TransactionMode::ReadWrite).await.unwrap();
    accounts
        .freeze_deletion(&mut tx, &request, 0)
        .await
        .unwrap();
    audit
        .append(
            &mut tx,
            request.operation,
            &IdentityAuditEvent::IdentityErased {
                request: request.id,
                occurred_at: request.deadline,
            },
        )
        .await
        .unwrap();
    // Inject a refusal at the final write on the same handle, then roll back everything.
    assert!(
        audit
            .append(
                &mut tx,
                request.operation,
                &IdentityAuditEvent::IdentityErased {
                    request: request.id,
                    occurred_at: request.deadline + Duration::seconds(1),
                }
            )
            .await
            .is_err()
    );
    f.uow.rollback(tx).await.unwrap();
    for query in [
        "SELECT count(*) FROM identity_audit",
        "SELECT count(*) FROM identity_deletions",
    ] {
        let count: i64 = sqlx::query_scalar(query).fetch_one(observer).await.unwrap();
        assert_eq!(count, 0);
    }
    let state: String = sqlx::query_scalar("SELECT state FROM identity_accounts WHERE id=$1")
        .bind(first.id.as_uuid())
        .fetch_one(observer)
        .await
        .unwrap();
    assert_eq!(state, "active");

    let mut tx = f.uow.begin(TransactionMode::ReadWrite).await.unwrap();
    accounts
        .freeze_deletion(&mut tx, &request, 0)
        .await
        .unwrap();
    audit
        .append(
            &mut tx,
            request.operation,
            &IdentityAuditEvent::IdentityErased {
                request: request.id,
                occurred_at: request.deadline,
            },
        )
        .await
        .unwrap();
    f.uow.commit(tx).await.unwrap();
    let deadline: OffsetDateTime =
        sqlx::query_scalar("SELECT deadline FROM identity_deletions WHERE id=$1")
            .bind(request.id.as_uuid())
            .fetch_one(observer)
            .await
            .unwrap();
    assert_eq!(deadline, request.deadline);

    for forbidden in [
        "CREATE TABLE identity_forbidden_ddl (id integer)",
        "ALTER ROLE tankhor_fixture_runtime CREATEDB",
        "UPDATE identity_audit SET occurred_at=occurred_at + interval '1 second'",
        "DELETE FROM identity_audit",
        "UPDATE identity_deletions SET deadline=deadline - interval '1 day'",
    ] {
        sqlstate(
            sqlx::query(forbidden).execute(observer).await.unwrap_err(),
            "42501",
        );
    }
    let owner = f.database.admin_pool();
    sqlstate(
        sqlx::query("UPDATE identity_deletions SET deadline=deadline - interval '1 day'")
            .execute(owner)
            .await
            .unwrap_err(),
        "23514",
    );
    sqlstate(
        sqlx::query("UPDATE identity_accounts SET phone_digest=$1 WHERE id=$2")
            .bind(first.phone.digest.as_bytes().as_slice())
            .bind(second.id.as_uuid())
            .execute(observer)
            .await
            .unwrap_err(),
        "23505",
    );
    sqlstate(sqlx::query("INSERT INTO identity_deletions (id,account_id,operation_key,accepted_at,deadline,setting_version,disclosed) \
         SELECT $1,$2,operation_key,accepted_at,deadline,setting_version,disclosed FROM identity_deletions WHERE id=$3")
        .bind(id(5)).bind(second.id.as_uuid()).bind(request.id.as_uuid())
        .execute(observer).await.unwrap_err(), "23505");
    let index: String = sqlx::query_scalar("SELECT indexdef FROM pg_indexes WHERE schemaname='public' AND indexname='identity_deletions_due'")
        .fetch_one(observer).await.unwrap();
    assert!(index.contains("(deadline, id)"));
    assert!(index.contains("WHERE") && index.contains("pending"));
    f.close().await;
}
