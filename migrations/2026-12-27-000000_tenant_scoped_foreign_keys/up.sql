-- Rows may only reference rows of their own tenant (issue #14).

-- Stop with an explanation if existing data already violates this. Such rows
-- can be the result of the vulnerability, so they are not changed silently.
DO $$
DECLARE
    bad_applications BIGINT;
    bad_role_users BIGINT;
    bad_role_applications BIGINT;
BEGIN
    SELECT count(*) INTO bad_applications
    FROM applications a JOIN storages s ON s.id = a.storage_id
    WHERE a.db_tenant_id IS NOT NULL AND s.db_tenant_id IS DISTINCT FROM a.db_tenant_id;

    SELECT count(*) INTO bad_role_users
    FROM roles r JOIN users u ON u.id = r.user_id
    WHERE r.db_tenant_id IS NOT NULL AND u.db_tenant_id IS DISTINCT FROM r.db_tenant_id;

    SELECT count(*) INTO bad_role_applications
    FROM roles r JOIN applications a ON a.id = r.application_id
    WHERE r.db_tenant_id IS NOT NULL AND a.db_tenant_id IS DISTINCT FROM r.db_tenant_id;

    IF bad_applications + bad_role_users + bad_role_applications > 0 THEN
        RAISE EXCEPTION 'tenet: cross-tenant references found (applications->storages: %, roles->users: %, roles->applications: %). Review and fix these rows before upgrading, see CHANGELOG.md.',
            bad_applications, bad_role_users, bad_role_applications;
    END IF;
END $$;

ALTER TABLE users ADD CONSTRAINT users_id_tenant_key UNIQUE (id, db_tenant_id);
ALTER TABLE storages ADD CONSTRAINT storages_id_tenant_key UNIQUE (id, db_tenant_id);
ALTER TABLE applications ADD CONSTRAINT applications_id_tenant_key UNIQUE (id, db_tenant_id);

ALTER TABLE applications ADD CONSTRAINT applications_storage_same_tenant_fkey
    FOREIGN KEY (storage_id, db_tenant_id) REFERENCES storages (id, db_tenant_id);
ALTER TABLE roles ADD CONSTRAINT roles_user_same_tenant_fkey
    FOREIGN KEY (user_id, db_tenant_id) REFERENCES users (id, db_tenant_id);
ALTER TABLE roles ADD CONSTRAINT roles_application_same_tenant_fkey
    FOREIGN KEY (application_id, db_tenant_id) REFERENCES applications (id, db_tenant_id);

-- Composite foreign keys are not checked if a column is NULL, so a row without
-- tenant must not reference anything. NOT VALID: applies to new writes only.
ALTER TABLE applications ADD CONSTRAINT applications_reference_needs_tenant
    CHECK (db_tenant_id IS NOT NULL OR storage_id IS NULL) NOT VALID;
ALTER TABLE roles ADD CONSTRAINT roles_reference_needs_tenant
    CHECK (db_tenant_id IS NOT NULL OR (user_id IS NULL AND application_id IS NULL)) NOT VALID;
