-- Existing rows have no trustworthy issuance epoch. Leave them NULL.
ALTER TABLE restore_enrollment_grants
    ADD COLUMN issuance_epoch numeric(20,0) CHECK (issuance_epoch BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN consumed_at timestamptz,
    ADD CHECK (consumed_at IS NULL OR
        (issuance_epoch IS NOT NULL AND issued_at <= consumed_at AND consumed_at < expires_at));

-- Snapshot under the administrator lock. An INSERT cannot choose its own epoch.
CREATE FUNCTION capture_restore_grant_epoch() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    SELECT security_epoch INTO STRICT NEW.issuance_epoch FROM admins
        WHERE id = NEW.target_id AND eligibility = 'deactivated' FOR UPDATE;
    IF NEW.consumed_at IS NOT NULL THEN RAISE EXCEPTION 'invalid initial grant state'; END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER restore_grant_capture BEFORE INSERT ON restore_enrollment_grants
    FOR EACH ROW EXECUTE FUNCTION capture_restore_grant_epoch();

CREATE FUNCTION enforce_single_restore_spend() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.consumed_at IS NOT NULL OR NEW.consumed_at IS NULL OR OLD.issuance_epoch IS NULL THEN
        RAISE EXCEPTION 'invalid grant consumption transition';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER restore_grant_single_spend BEFORE UPDATE OF consumed_at ON restore_enrollment_grants
    FOR EACH ROW EXECUTE FUNCTION enforce_single_restore_spend();
GRANT UPDATE(consumed_at) ON restore_enrollment_grants TO tankhor_fixture_runtime;
