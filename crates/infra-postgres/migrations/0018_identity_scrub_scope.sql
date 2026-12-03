-- Phone abuse windows retain their independent keys; the restricted scrub can
-- now remove both windows for a deleted subject without touching network budgets.
ALTER TABLE identity_rate_windows ADD COLUMN phone_subject identity_key
    CHECK (NOT network OR phone_subject IS NULL);
CREATE INDEX identity_rate_phone_subject ON identity_rate_windows (phone_subject)
    WHERE phone_subject IS NOT NULL;
GRANT UPDATE (phone_subject), DELETE ON identity_rate_windows TO tankhor_fixture_runtime;

-- A restored request never creates a settlement handoff. Purge that earlier
-- history when a later request finally erases the account.
CREATE FUNCTION guard_identity_deletion_purge() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.status <> 'restored' THEN
        RAISE check_violation USING MESSAGE = 'only restored identity deletion rows may be purged';
    END IF;
    RETURN OLD;
END;
$$;
CREATE TRIGGER identity_deletion_purge_guard BEFORE DELETE ON identity_deletions
    FOR EACH ROW EXECUTE FUNCTION guard_identity_deletion_purge();
GRANT DELETE ON identity_deletions TO tankhor_fixture_runtime;
