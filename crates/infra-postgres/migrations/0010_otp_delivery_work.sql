-- Pre-eligibility requests: neither an administrator FK nor a challenge exists yet.
CREATE TABLE admin_otp_delivery_work (
    id uuid PRIMARY KEY,
    identity_digest bytea NOT NULL CHECK (octet_length(identity_digest) = 32),
    browser_digest bytea NOT NULL CHECK (octet_length(browser_digest) = 32),
    purpose text NOT NULL CHECK (purpose IN ('sign_in', 'addition', 'recovery')),
    predecessor uuid,
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL CHECK (expires_at > created_at),
    recipient_envelope bytea NOT NULL CHECK (octet_length(recipient_envelope) > 0),
    UNIQUE NULLS NOT DISTINCT (identity_digest, browser_digest, purpose, predecessor)
);
CREATE INDEX admin_otp_delivery_expires ON admin_otp_delivery_work (expires_at);
GRANT SELECT, INSERT, UPDATE, DELETE ON admin_otp_delivery_work TO tankhor_fixture_runtime;
