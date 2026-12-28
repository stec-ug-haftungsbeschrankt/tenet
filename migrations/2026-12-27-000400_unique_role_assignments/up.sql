-- One role per user and application, and no rows without tenant or reference
-- (issue #30). Existing rows are never changed or removed here.
DO $$
DECLARE
    incomplete BIGINT;
    duplicates BIGINT;
BEGIN
    SELECT (SELECT count(*) FROM users WHERE db_tenant_id IS NULL)
         + (SELECT count(*) FROM storages WHERE db_tenant_id IS NULL)
         + (SELECT count(*) FROM applications WHERE db_tenant_id IS NULL)
         + (SELECT count(*) FROM roles
            WHERE db_tenant_id IS NULL OR user_id IS NULL OR application_id IS NULL)
    INTO incomplete;

    SELECT count(*) INTO duplicates FROM (
        SELECT user_id, application_id FROM roles GROUP BY 1, 2 HAVING count(*) > 1
    ) d;

    IF incomplete + duplicates > 0 THEN
        RAISE EXCEPTION 'tenet: % rows without tenant or reference and % users with several roles for one application. Fix these rows before upgrading, see CHANGELOG.md.', incomplete, duplicates;
    END IF;
END $$;

ALTER TABLE applications DROP CONSTRAINT applications_reference_needs_tenant;
ALTER TABLE roles DROP CONSTRAINT roles_reference_needs_tenant;

ALTER TABLE users ALTER COLUMN db_tenant_id SET NOT NULL;
ALTER TABLE storages ALTER COLUMN db_tenant_id SET NOT NULL;
ALTER TABLE applications ALTER COLUMN db_tenant_id SET NOT NULL;
ALTER TABLE roles ALTER COLUMN db_tenant_id SET NOT NULL,
    ALTER COLUMN user_id SET NOT NULL,
    ALTER COLUMN application_id SET NOT NULL;

ALTER TABLE roles ADD CONSTRAINT roles_user_application_key UNIQUE (user_id, application_id);
