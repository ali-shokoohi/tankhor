-- Coordinator identity is an independent principal namespace. Existing admin
-- events keep their actor type, action constraints and append-only guards.
ALTER TABLE audit_log DROP CONSTRAINT audit_log_actor_type_check,
    DROP CONSTRAINT audit_log_action_check;
ALTER TABLE audit_log ADD CONSTRAINT audit_log_actor_action_check CHECK (
    (actor_type = 'admin' AND action IN ('otp_requested','primary_verified','signed_in',
        'enrollment_started','enrollment_confirmed','invited','recovered','published',
        'scheduled_cancelled','scheduled','approved','rollback_created','foundation_seeded','draft_saved','previewed'))
    OR (actor_type = 'recovery_coordinator' AND action='restore_enrollment_granted'
        AND reason_code='admin_recovery' AND subject_type='admin'));

CREATE TABLE restore_apply_dispositions (
    approval_id uuid PRIMARY KEY,
    restore_generation uuid NOT NULL,
    database_instance uuid NOT NULL,
    target_id uuid NOT NULL REFERENCES admins(id),
    statement_digest bytea NOT NULL CHECK(octet_length(statement_digest)=32),
    identity_binding bytea NOT NULL CHECK(octet_length(identity_binding)=32),
    coordinator_id uuid NOT NULL,
    registry_consumption_id uuid NOT NULL UNIQUE,
    audit_event_id uuid NOT NULL UNIQUE REFERENCES audit_log(id) DEFERRABLE INITIALLY DEFERRED,
    UNIQUE(restore_generation,target_id), UNIQUE(approval_id,target_id)
);
CREATE TABLE restore_enrollment_grants (
    approval_id uuid PRIMARY KEY, target_id uuid NOT NULL,
    issued_at timestamptz NOT NULL, expires_at timestamptz NOT NULL CHECK(expires_at>issued_at),
    FOREIGN KEY(approval_id,target_id) REFERENCES restore_apply_dispositions(approval_id,target_id)
);
GRANT SELECT, INSERT ON restore_apply_dispositions,restore_enrollment_grants TO tankhor_fixture_runtime;
