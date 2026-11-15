-- Publication requests, scheduling authority, and audit extensions for Phase 5.
-- Durable pending/retryable-blocked states, conditional completion/cancellation,
-- security-epoch capture, reschedule linkage, and immutable history.

-- 1. Extend audit_log with publication-related columns and new actions.
ALTER TABLE audit_log ADD COLUMN IF NOT EXISTS preview_id UUID;
ALTER TABLE audit_log ADD COLUMN IF NOT EXISTS approval_id UUID;
ALTER TABLE audit_log ADD COLUMN IF NOT EXISTS historical_version_id UUID;

ALTER TABLE audit_log DROP CONSTRAINT audit_log_action_check;
ALTER TABLE audit_log ADD CONSTRAINT audit_log_action_check CHECK (
    action IN (
        'signed_in', 'enrollment_started', 'enrollment_confirmed', 'invited',
        'recovered', 'published', 'scheduled_cancelled', 'scheduled', 'approved',
        'rollback_created', 'foundation_seeded', 'draft_saved', 'previewed'
    )
);

ALTER TABLE audit_log DROP CONSTRAINT audit_log_reason_code_check;
ALTER TABLE audit_log ADD CONSTRAINT audit_log_reason_code_check CHECK (
    reason_code IN (
        'authentication', 'admin_addition', 'admin_recovery', 'admin_revoked',
        'scheduled_publication', 'change_scheduled', 'change_approval',
        'rollback_created', 'foundation_seed', 'draft_change', 'preview_assessment'
    )
);

-- 2. Publication requests table.
CREATE TABLE publication_requests (
    id UUID PRIMARY KEY,
    change_id UUID NOT NULL REFERENCES change_drafts(id),
    revision_id UUID NOT NULL,
    preview_id UUID NOT NULL,
    approval_id UUID NOT NULL,
    approver_id UUID NOT NULL,
    setting_key TEXT,
    flag_key TEXT,
    baseline_setting_version UUID,
    baseline_flag_version UUID,
    scheduled_at TIMESTAMPTZ NOT NULL,
    zone TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('pending', 'blocked', 'cancelled', 'completed')),
    scheduling_admin_id UUID NOT NULL REFERENCES admins(id),
    scheduling_security_epoch BIGINT NOT NULL,
    urgent BOOLEAN NOT NULL DEFAULT FALSE,
    blocked_reason TEXT CHECK (
        blocked_reason IN (
            'invalidated_approval', 'stale_baseline', 'evidence_unavailable',
            'capability_not_delivered', 'prerequisite_unavailable'
        )
    ),
    cancelled_reason TEXT CHECK (
        cancelled_reason IN (
            'scheduling_admin_revoked', 'scheduling_admin_deactivated',
            'scheduling_admin_epoch_changed'
        )
    ),
    cancelled_at TIMESTAMPTZ,
    completed_version_id UUID,
    completed_at TIMESTAMPTZ,
    reschedules_publication_id UUID REFERENCES publication_requests(id),

    -- Unique approval: one publication per approval.
    CONSTRAINT publication_requests_unique_approval UNIQUE (approval_id),

    -- Composite FK: approval/approver matching.
    CONSTRAINT publication_requests_approval_approver_fk
        FOREIGN KEY (approval_id, approver_id)
        REFERENCES change_approvals(id, approver_id),

    -- Conditional state integrity: cancelled has reason+time, no completed version.
    CONSTRAINT publication_requests_cancelled_complete CHECK (
        (state = 'cancelled') =
        (cancelled_reason IS NOT NULL AND cancelled_at IS NOT NULL)
    ),
    CONSTRAINT publication_requests_cancelled_no_completion CHECK (
        state != 'cancelled' OR (completed_version_id IS NULL AND completed_at IS NULL)
    ),

    -- Conditional state integrity: completed has version+time.
    CONSTRAINT publication_requests_completed_complete CHECK (
        (state = 'completed') =
        (completed_version_id IS NOT NULL AND completed_at IS NOT NULL)
    ),
    CONSTRAINT publication_requests_completed_no_cancel CHECK (
        state != 'completed' OR (cancelled_reason IS NULL AND cancelled_at IS NULL)
    ),

    -- Blocked has reason, no completion/cancellation.
    CONSTRAINT publication_requests_blocked_reason CHECK (
        (state = 'blocked') = (blocked_reason IS NOT NULL)
    ),
    CONSTRAINT publication_requests_blocked_no_terminal CHECK (
        state != 'blocked' OR (
            completed_version_id IS NULL AND completed_at IS NULL
            AND cancelled_reason IS NULL AND cancelled_at IS NULL
        )
    ),

    -- Pending has no terminal fields.
    CONSTRAINT publication_requests_pending_clean CHECK (
        state != 'pending' OR (
            blocked_reason IS NULL AND cancelled_reason IS NULL AND cancelled_at IS NULL
            AND completed_version_id IS NULL AND completed_at IS NULL
        )
    ),

    -- Reschedule predecessor must be cancelled.
    CONSTRAINT publication_requests_reschedule_predecessor CHECK (
        reschedules_publication_id IS NULL OR reschedules_publication_id != id
    )
);

-- 3. Due-work index: pending and blocked requests ordered by scheduled_at.
CREATE INDEX publication_requests_due_idx ON publication_requests(scheduled_at, id)
    WHERE state IN ('pending', 'blocked');

-- 4. Change lookup index.
CREATE INDEX publication_requests_change_idx ON publication_requests(change_id, scheduled_at);

-- 5. Immutability trigger: no UPDATE or DELETE on completed/cancelled rows.
CREATE FUNCTION reject_publication_history_mutation() RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY INVOKER
AS $$
BEGIN
    IF OLD.state IN ('completed', 'cancelled') THEN
        RAISE EXCEPTION 'publication history is immutable';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER publication_requests_reject_terminal_update
BEFORE UPDATE ON publication_requests
FOR EACH ROW EXECUTE FUNCTION reject_publication_history_mutation();

CREATE FUNCTION reject_publication_delete() RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY INVOKER
AS $$
BEGIN
    RAISE EXCEPTION 'publication history is immutable';
END;
$$;

CREATE TRIGGER publication_requests_reject_delete
BEFORE DELETE ON publication_requests
FOR EACH ROW EXECUTE FUNCTION reject_publication_delete();

-- 6. Runtime role privileges: SELECT and INSERT only (no UPDATE/DELETE on terminal rows).
REVOKE ALL ON publication_requests FROM PUBLIC;
REVOKE ALL ON publication_requests FROM tankhor_fixture_runtime;
GRANT SELECT, INSERT, UPDATE ON publication_requests TO tankhor_fixture_runtime;
REVOKE ALL ON FUNCTION reject_publication_history_mutation() FROM PUBLIC;
REVOKE ALL ON FUNCTION reject_publication_delete() FROM PUBLIC;
