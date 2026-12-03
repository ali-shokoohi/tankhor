# Build tooling before Cargo/IDE tests that need the PostgreSQL fallback.
test-tools:
    cargo build -p testkit --bin fixture-runner

test-down: test-tools
    bash scripts/test-down.sh

test:
    cargo nextest run --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks,identity/mocks

# Scope the online URL and protected pgpass to a fixture-owned child process.
sqlx-prepare: test-tools
    target/debug/fixture-runner run-child just _sqlx-online prepare

sqlx-check: test-tools
    target/debug/fixture-runner run-child just _sqlx-online check
    SQLX_OFFLINE=true cargo check --locked --workspace --all-targets --all-features

[private]
_sqlx-online operation:
    #!/usr/bin/env bash
    set -euo pipefail
    db="tankhor_prepare_$(python3 -c 'import uuid; print(uuid.uuid4().hex)')"
    createdb --maintenance-db="$DATABASE_URL" --owner=tankhor_fixture_migration "$db"
    admin_url="$DATABASE_URL"
    trap 'dropdb --maintenance-db="$admin_url" "$db"' EXIT
    endpoint="${admin_url#*@}"
    endpoint="${endpoint%/*}/$db"
    export DATABASE_URL="postgresql://tankhor_fixture_migration@$endpoint" SQLX_OFFLINE=false
    cargo sqlx migrate run --source crates/infra-postgres/migrations
    psql -X -v ON_ERROR_STOP=1 -d "$DATABASE_URL" -c 'GRANT USAGE ON SCHEMA public TO tankhor_fixture_preparation; GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO tankhor_fixture_preparation'
    export DATABASE_URL="postgresql://tankhor_fixture_preparation@$endpoint"
    case '{{operation}}' in
      prepare) cargo sqlx prepare --workspace -- --all-targets --all-features ;;
      check) cargo sqlx prepare --check --workspace -- --all-targets --all-features ;;
      *) exit 2 ;;
    esac
