-- A schedule request has approver/scheduled time but no worker execution fields yet.
-- Executed publication/cancellation events still require all four attribution fields.
ALTER TABLE audit_log DROP CONSTRAINT audit_log_schedule_complete;
ALTER TABLE audit_log ADD CONSTRAINT audit_log_schedule_complete CHECK (
    (
        executed_by IS NULL
        AND executed_at IS NULL
        AND (
            num_nonnulls(approver_id, scheduled_at) IN (0, 2)
            OR (
                action = 'scheduled'
                AND approver_id IS NULL
                AND scheduled_at IS NOT NULL
            )
        )
    )
    OR num_nonnulls(executed_by, approver_id, scheduled_at, executed_at) = 4
);

-- A schedule request identifies its approved revision; the revision owns its baseline.
ALTER TABLE audit_log DROP CONSTRAINT audit_log_change_identity_complete;
ALTER TABLE audit_log ADD CONSTRAINT audit_log_change_identity_complete CHECK (
    (revision_id IS NULL) = (baseline_version_id IS NULL)
    OR (
        action = 'scheduled'
        AND revision_id IS NOT NULL
        AND baseline_version_id IS NULL
    )
);
