-- End-user identity is independent of the Console's accounts and credentials.
CREATE DOMAIN identity_key AS bytea CHECK (octet_length(VALUE) = 32);

CREATE TABLE identity_accounts (
    id uuid PRIMARY KEY,
    phone_digest identity_key NOT NULL UNIQUE,
    encrypted_phone bytea NOT NULL CHECK (octet_length(encrypted_phone) > 0),
    state text NOT NULL CHECK (state IN ('active','pending','blocked','deactivated')),
    generation bigint NOT NULL CHECK (generation >= 0),
    phone_version bigint NOT NULL CHECK (phone_version >= 0),
    version bigint NOT NULL CHECK (version >= 0),
    locale text NOT NULL CHECK (locale IN ('fa','en')),
    theme text NOT NULL CHECK (theme IN ('system','light','dark'))
);

CREATE TABLE identity_deletions (
    id uuid PRIMARY KEY,
    account_id uuid REFERENCES identity_accounts(id),
    operation_key identity_key UNIQUE,
    accepted_at timestamptz,
    deadline timestamptz NOT NULL,
    setting_version uuid,
    disclosed bigint CHECK (disclosed >= 0),
    status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','restored','erased')),
    CONSTRAINT identity_deletion_terms CHECK (
        (status = 'erased' AND num_nonnulls(account_id,operation_key,accepted_at,setting_version,disclosed) = 0)
        OR (status <> 'erased' AND num_nonnulls(account_id,operation_key,accepted_at,setting_version,disclosed) = 5
            AND deadline > accepted_at)
    )
);
CREATE UNIQUE INDEX identity_deletions_pending_account ON identity_deletions (account_id) WHERE status = 'pending';
CREATE INDEX identity_deletions_due ON identity_deletions (deadline, id) WHERE status = 'pending';

CREATE FUNCTION guard_identity_deletion() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.id IS DISTINCT FROM NEW.id OR OLD.deadline IS DISTINCT FROM NEW.deadline
        OR OLD.status = 'erased'
        OR (NEW.status <> 'erased' AND
            (OLD.account_id,OLD.operation_key,OLD.accepted_at,OLD.setting_version,OLD.disclosed)
            IS DISTINCT FROM
            (NEW.account_id,NEW.operation_key,NEW.accepted_at,NEW.setting_version,NEW.disclosed))
        OR NOT ((OLD.status = 'pending' AND NEW.status IN ('restored','erased'))
            OR (OLD.status = 'restored' AND NEW.status = 'erased')) THEN
        RAISE check_violation USING MESSAGE = 'invalid transition of immutable identity deletion terms';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER identity_deletion_terms_immutable BEFORE UPDATE ON identity_deletions
    FOR EACH ROW EXECUTE FUNCTION guard_identity_deletion();

CREATE TABLE identity_challenges (
    id uuid PRIMARY KEY,
    phone_digest identity_key NOT NULL,
    browser_digest identity_key NOT NULL,
    binding bytea NOT NULL CHECK (octet_length(binding) IN (1,17,89,121)),
    bound_account uuid REFERENCES identity_accounts(id),
    restore_request uuid REFERENCES identity_deletions(id),
    otp_digest identity_key NOT NULL,
    expires_at timestamptz NOT NULL,
    resend_at timestamptz NOT NULL,
    attempts_left bigint NOT NULL CHECK (attempts_left BETWEEN 0 AND 4294967295),
    state text NOT NULL CHECK (state IN ('pending','consumed','superseded')),
    operation_key identity_key NOT NULL UNIQUE,
    CHECK (CASE get_byte(binding,0)
        WHEN 0 THEN length(binding) = 1 AND bound_account IS NULL AND restore_request IS NULL
        WHEN 1 THEN length(binding) = 17 AND bound_account IS NULL AND restore_request IS NOT NULL
            AND substring(binding FROM 2 FOR 16) = uuid_send(restore_request)
        WHEN 2 THEN length(binding) = 89 AND bound_account IS NOT NULL AND restore_request IS NULL
            AND substring(binding FROM 2 FOR 16) = uuid_send(bound_account)
        WHEN 3 THEN length(binding) = 89 AND bound_account IS NOT NULL AND restore_request IS NULL
            AND substring(binding FROM 2 FOR 16) = uuid_send(bound_account)
        WHEN 4 THEN length(binding) = 121 AND bound_account IS NOT NULL AND restore_request IS NULL
            AND substring(binding FROM 2 FOR 16) = uuid_send(bound_account)
        ELSE false END)
);
CREATE INDEX identity_challenges_phone ON identity_challenges (phone_digest, browser_digest);
CREATE INDEX identity_challenges_account ON identity_challenges (bound_account) WHERE bound_account IS NOT NULL;
CREATE INDEX identity_challenges_restore ON identity_challenges (restore_request) WHERE restore_request IS NOT NULL;

CREATE TABLE identity_otp_attempts (
    challenge_id uuid NOT NULL REFERENCES identity_challenges(id) ON DELETE CASCADE,
    operation_key identity_key NOT NULL,
    PRIMARY KEY (challenge_id,operation_key)
);
CREATE TABLE identity_dispatches (
    challenge_id uuid NOT NULL REFERENCES identity_challenges(id) ON DELETE CASCADE,
    secondary boolean NOT NULL,
    outcome text CHECK (outcome IN ('accepted','rejected','unavailable','unknown')),
    PRIMARY KEY (challenge_id,secondary)
);

CREATE TABLE identity_change_proofs (
    id identity_key PRIMARY KEY,
    account_id uuid NOT NULL REFERENCES identity_accounts(id),
    binding bytea NOT NULL,
    expires_at timestamptz NOT NULL,
    consumed_at timestamptz CHECK (consumed_at < expires_at),
    CHECK (substring(binding FROM 2 FOR 16) = uuid_send(account_id) AND
        CASE get_byte(binding,0)
            WHEN 2 THEN length(binding) = 89
            WHEN 3 THEN length(binding) = 89
            WHEN 4 THEN length(binding) = 121
            ELSE false END)
);
CREATE INDEX identity_change_proofs_account ON identity_change_proofs (account_id);

CREATE TABLE identity_approvals (
    id identity_key PRIMARY KEY,
    case_key identity_key NOT NULL,
    reason text NOT NULL CHECK (reason IN ('lost_number','recycled_number')),
    actor_id uuid NOT NULL,
    proof_id identity_key NOT NULL REFERENCES identity_change_proofs(id) ON DELETE CASCADE,
    account_id uuid NOT NULL REFERENCES identity_accounts(id),
    phone_version bigint NOT NULL CHECK (phone_version >= 0),
    phone_digest identity_key NOT NULL,
    flow_key identity_key NOT NULL,
    expires_at timestamptz NOT NULL,
    consumed_at timestamptz CHECK (consumed_at < expires_at)
);
CREATE INDEX identity_approvals_proof ON identity_approvals (proof_id);
CREATE INDEX identity_approvals_account ON identity_approvals (account_id);

CREATE TABLE identity_sessions (
    id uuid PRIMARY KEY,
    account_id uuid NOT NULL REFERENCES identity_accounts(id),
    bearer_digest identity_key NOT NULL UNIQUE,
    generation bigint NOT NULL CHECK (generation >= 0),
    issued_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL CHECK (expires_at > issued_at),
    revoked_at timestamptz
);
CREATE INDEX identity_sessions_account ON identity_sessions (account_id);

CREATE TABLE identity_origins (
    origin_key identity_key PRIMARY KEY,
    browser_digest identity_key NOT NULL,
    expires_at timestamptz NOT NULL,
    selection bytea NOT NULL,
    disposition text CHECK (disposition IN ('resume','cancel'))
);
CREATE INDEX identity_origins_browser ON identity_origins (browser_digest);

CREATE TABLE identity_rate_windows (
    verify boolean NOT NULL,
    network boolean NOT NULL,
    scope_key identity_key NOT NULL,
    window_end timestamptz NOT NULL,
    count bigint NOT NULL CHECK (count BETWEEN 1 AND 4294967295),
    PRIMARY KEY (verify,network,scope_key)
);

CREATE TABLE identity_audit (
    event_key identity_key PRIMARY KEY,
    actor_id uuid,
    case_key identity_key,
    reason text CHECK (reason IN ('lost_number','recycled_number')),
    request_id uuid,
    occurred_at timestamptz NOT NULL,
    CHECK ((request_id IS NULL AND num_nonnulls(actor_id,case_key,reason) = 3)
           OR (request_id IS NOT NULL AND num_nonnulls(actor_id,case_key,reason) = 0))
);

GRANT SELECT, INSERT ON identity_accounts, identity_deletions, identity_challenges,
    identity_otp_attempts, identity_dispatches, identity_change_proofs, identity_approvals,
    identity_sessions, identity_origins, identity_rate_windows, identity_audit TO tankhor_fixture_runtime;
GRANT DELETE ON identity_accounts, identity_challenges, identity_change_proofs,
    identity_sessions, identity_origins TO tankhor_fixture_runtime;
GRANT UPDATE (phone_digest,encrypted_phone,state,generation,phone_version,version,locale,theme)
    ON identity_accounts TO tankhor_fixture_runtime;
GRANT UPDATE (status,account_id,operation_key,accepted_at,setting_version,disclosed)
    ON identity_deletions TO tankhor_fixture_runtime;
GRANT UPDATE (attempts_left,state) ON identity_challenges TO tankhor_fixture_runtime;
GRANT UPDATE (outcome) ON identity_dispatches TO tankhor_fixture_runtime;
GRANT UPDATE (consumed_at) ON identity_change_proofs, identity_approvals TO tankhor_fixture_runtime;
GRANT UPDATE (revoked_at) ON identity_sessions TO tankhor_fixture_runtime;
GRANT UPDATE (disposition) ON identity_origins TO tankhor_fixture_runtime;
GRANT UPDATE (window_end,count) ON identity_rate_windows TO tankhor_fixture_runtime;
