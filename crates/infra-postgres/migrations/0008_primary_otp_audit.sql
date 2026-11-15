-- Allow the two safe, typed primary-OTP workflow audit actions.
ALTER TABLE audit_log DROP CONSTRAINT audit_log_action_check;
ALTER TABLE audit_log ADD CONSTRAINT audit_log_action_check CHECK (
    action IN (
        'otp_requested', 'primary_verified',
        'signed_in', 'enrollment_started', 'enrollment_confirmed', 'invited',
        'recovered', 'published', 'scheduled_cancelled', 'scheduled', 'approved',
        'rollback_created', 'foundation_seeded', 'draft_saved', 'previewed'
    )
);
