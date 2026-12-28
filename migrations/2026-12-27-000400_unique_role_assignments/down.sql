ALTER TABLE roles DROP CONSTRAINT roles_user_application_key;

ALTER TABLE users ALTER COLUMN db_tenant_id DROP NOT NULL;
ALTER TABLE storages ALTER COLUMN db_tenant_id DROP NOT NULL;
ALTER TABLE applications ALTER COLUMN db_tenant_id DROP NOT NULL;
ALTER TABLE roles ALTER COLUMN db_tenant_id DROP NOT NULL,
    ALTER COLUMN user_id DROP NOT NULL,
    ALTER COLUMN application_id DROP NOT NULL;

ALTER TABLE applications ADD CONSTRAINT applications_reference_needs_tenant
    CHECK (db_tenant_id IS NOT NULL OR storage_id IS NULL) NOT VALID;
ALTER TABLE roles ADD CONSTRAINT roles_reference_needs_tenant
    CHECK (db_tenant_id IS NOT NULL OR (user_id IS NULL AND application_id IS NULL)) NOT VALID;
