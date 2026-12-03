ALTER TABLE identity_origins
    ADD COLUMN resume_account uuid,
    ADD COLUMN resume_challenge uuid,
    ADD COLUMN resume_operation identity_key UNIQUE,
    ADD CONSTRAINT identity_origin_authority_complete CHECK (
        num_nonnulls(resume_account, resume_challenge, resume_operation) = 0 OR
        (disposition IS NOT DISTINCT FROM 'resume' AND
         num_nonnulls(resume_account, resume_challenge, resume_operation) = 3)
    );
CREATE INDEX identity_origins_resume_account ON identity_origins (resume_account)
    WHERE resume_account IS NOT NULL;
GRANT UPDATE (resume_account, resume_challenge, resume_operation)
    ON identity_origins TO tankhor_fixture_runtime;
