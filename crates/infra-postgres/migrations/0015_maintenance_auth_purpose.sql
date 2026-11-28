-- The suffix is the full approval primary key (0012), never a target lookup
-- or a reusable "recovery" tag. Keep ordinary rows and their indexes intact.
ALTER TABLE admin_otp_delivery_work DROP CONSTRAINT admin_otp_delivery_work_purpose_check,
    ADD CONSTRAINT admin_otp_delivery_work_purpose_check CHECK (
        purpose IN ('sign_in','addition','recovery') OR purpose ~ '^maintenance:[0-9a-f]{32}$');
ALTER TABLE admin_otp_challenges DROP CONSTRAINT admin_otp_challenges_purpose_check,
    ADD CONSTRAINT admin_otp_challenges_purpose_check CHECK (
        purpose IN ('sign_in','addition','recovery') OR purpose ~ '^maintenance:[0-9a-f]{32}$');
ALTER TABLE admin_session_states DROP CONSTRAINT admin_session_states_purpose_check,
    ADD CONSTRAINT admin_session_states_purpose_check CHECK (
        purpose IN ('sign_in','addition','recovery') OR purpose ~ '^maintenance:[0-9a-f]{32}$'),
    DROP CONSTRAINT admin_session_states_provisioning_phase,
    ADD CONSTRAINT admin_session_states_provisioning_phase CHECK (
        provisioning_key_id IS NULL AND provisioning_presented_at IS NULL OR
        (phase='totp' AND (purpose IN ('addition','recovery') OR purpose ~ '^maintenance:[0-9a-f]{32}$')));

CREATE FUNCTION reject_auth_purpose_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'authentication purpose is immutable';
END;
$$;
CREATE TRIGGER immutable_otp_work_purpose BEFORE UPDATE OF purpose ON admin_otp_delivery_work
    FOR EACH ROW WHEN (OLD.purpose IS DISTINCT FROM NEW.purpose) EXECUTE FUNCTION reject_auth_purpose_change();
CREATE TRIGGER immutable_otp_challenge_purpose BEFORE UPDATE OF purpose ON admin_otp_challenges
    FOR EACH ROW WHEN (OLD.purpose IS DISTINCT FROM NEW.purpose) EXECUTE FUNCTION reject_auth_purpose_change();
CREATE TRIGGER immutable_pending_purpose BEFORE UPDATE OF purpose ON admin_session_states
    FOR EACH ROW WHEN (OLD.purpose IS DISTINCT FROM NEW.purpose) EXECUTE FUNCTION reject_auth_purpose_change();

ALTER TABLE audit_log DROP CONSTRAINT audit_log_actor_action_check,
    ADD CONSTRAINT audit_log_actor_action_check CHECK (
        (actor_type='admin' AND action IN ('otp_requested','primary_verified','signed_in',
            'enrollment_started','enrollment_confirmed','invited','recovered','published',
            'scheduled_cancelled','scheduled','approved','rollback_created','foundation_seeded','draft_saved','previewed'))
        OR (actor_type='recovery_coordinator' AND action='restore_enrollment_granted'
            AND reason_code='admin_recovery' AND subject_type='admin')
        OR (actor_type='admin' AND action='maintenance_enrollment_completed'
            AND reason_code='admin_recovery' AND subject_type='admin' AND actor_id=subject_id
            AND factor IS NOT NULL AND num_nonnulls(before_eligibility,after_eligibility,
                before_eligible,after_eligible,approver_id,executed_by,scheduled_at,executed_at,
                revision_id,baseline_version_id,revision_digest,before_value,after_value,
                draft_scheduled_at,draft_scheduled_zone,preview_id,approval_id,historical_version_id)=0));
