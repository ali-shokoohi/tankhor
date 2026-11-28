-- A cleared operational outcome is distinct from an uncertain submission.
ALTER TABLE admin_otp_challenges ALTER COLUMN submission_category DROP NOT NULL;
CREATE TABLE admin_otp_provider_attempts (
    challenge_id uuid NOT NULL REFERENCES admin_otp_challenges(id),
    provider text NOT NULL CHECK (provider IN ('primary','fallback')),
    started_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL CHECK (started_at < expires_at),
    finalized_at timestamptz CHECK (finalized_at >= started_at),
    outcome text CHECK (outcome IN ('accepted','rejected','unknown','unavailable')),
    PRIMARY KEY (challenge_id, provider),
    CHECK ((finalized_at IS NULL) = (outcome IS NULL))
);
CREATE INDEX otp_attempt_hard_deadline ON admin_otp_provider_attempts(expires_at);
CREATE INDEX otp_attempt_terminal_deadline ON admin_otp_provider_attempts(finalized_at) WHERE finalized_at IS NOT NULL;
GRANT SELECT, INSERT, UPDATE, DELETE ON admin_otp_provider_attempts TO tankhor_fixture_runtime;
