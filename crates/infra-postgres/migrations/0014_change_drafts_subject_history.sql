-- Drafts are retained after publication. The draft ID, not its subject,
-- identifies a creation request; live-version comparison protects publication.
DROP INDEX change_drafts_one_open_per_subject;
CREATE INDEX change_drafts_by_subject ON change_drafts (COALESCE(setting_key, flag_key));
