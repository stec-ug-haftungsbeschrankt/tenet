ALTER TABLE roles DROP CONSTRAINT roles_reference_needs_tenant;
ALTER TABLE applications DROP CONSTRAINT applications_reference_needs_tenant;

ALTER TABLE roles DROP CONSTRAINT roles_application_same_tenant_fkey;
ALTER TABLE roles DROP CONSTRAINT roles_user_same_tenant_fkey;
ALTER TABLE applications DROP CONSTRAINT applications_storage_same_tenant_fkey;

ALTER TABLE applications DROP CONSTRAINT applications_id_tenant_key;
ALTER TABLE storages DROP CONSTRAINT storages_id_tenant_key;
ALTER TABLE users DROP CONSTRAINT users_id_tenant_key;
