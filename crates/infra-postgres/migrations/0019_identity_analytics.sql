-- 002 PRD §13: redacted behavioural telemetry, separate from the restricted identity
-- audit. Closed vocabulary; columns carry only bounded categories, provider slots,
-- bounded reasons, the new/returning flag and the already-disclosed balance figure.
CREATE TABLE identity_analytics (
    event_key identity_key PRIMARY KEY,
    account_id uuid,
    event_name text NOT NULL CHECK (event_name IN
        ('auth_prompt_shown','auth_code_sent','auth_code_failed','auth_completed',
         'auth_cancelled','account_deletion_requested','account_restored',
         'account_deleted_final')),
    origin text CHECK (origin IN
        ('account_access','tryon','set_aside','permanent_photo','saved','ring_model',
         'sample','create_project')),
    provider text CHECK (provider IN ('primary','secondary')),
    reason text CHECK (reason IN ('rejected','unavailable','unknown')),
    new_account boolean,
    disclosed bigint CHECK (disclosed >= 0),
    occurred_at timestamptz NOT NULL,
    CONSTRAINT identity_analytics_shape CHECK (
        (event_name = 'auth_prompt_shown' AND origin IS NOT NULL
            AND num_nonnulls(account_id,provider,reason,new_account,disclosed) = 0)
        OR (event_name = 'auth_code_sent' AND provider IS NOT NULL
            AND num_nonnulls(account_id,origin,reason,new_account,disclosed) = 0)
        OR (event_name = 'auth_code_failed' AND provider IS NOT NULL AND reason IS NOT NULL
            AND num_nonnulls(account_id,origin,new_account,disclosed) = 0)
        OR (event_name = 'auth_completed' AND account_id IS NOT NULL AND origin IS NOT NULL
            AND new_account IS NOT NULL AND num_nonnulls(provider,reason,disclosed) = 0)
        OR (event_name = 'auth_cancelled' AND origin IS NOT NULL
            AND num_nonnulls(account_id,provider,reason,new_account,disclosed) = 0)
        OR (event_name = 'account_deletion_requested' AND account_id IS NOT NULL
            AND disclosed IS NOT NULL AND num_nonnulls(origin,provider,reason,new_account) = 0)
        OR (event_name IN ('account_restored','account_deleted_final')
            AND account_id IS NOT NULL
            AND num_nonnulls(origin,provider,reason,new_account,disclosed) = 0)
    )
);

GRANT SELECT, INSERT ON identity_analytics TO tankhor_fixture_runtime;
