-- Deleting a tenant removes everything it owns; deleting a user or application
-- removes its roles (issue #21). The references from applications to storages
-- keep the default NO ACTION: a storage in use cannot be deleted, and because
-- that is checked at the end of the statement, deleting a whole tenant works.
ALTER TABLE users DROP CONSTRAINT users_db_tenant_id_fkey,
    ADD CONSTRAINT users_db_tenant_id_fkey FOREIGN KEY (db_tenant_id) REFERENCES tenants (id) ON DELETE CASCADE;
ALTER TABLE storages DROP CONSTRAINT storages_db_tenant_id_fkey,
    ADD CONSTRAINT storages_db_tenant_id_fkey FOREIGN KEY (db_tenant_id) REFERENCES tenants (id) ON DELETE CASCADE;
ALTER TABLE applications DROP CONSTRAINT applications_db_tenant_id_fkey,
    ADD CONSTRAINT applications_db_tenant_id_fkey FOREIGN KEY (db_tenant_id) REFERENCES tenants (id) ON DELETE CASCADE;
ALTER TABLE roles DROP CONSTRAINT roles_db_tenant_id_fkey,
    ADD CONSTRAINT roles_db_tenant_id_fkey FOREIGN KEY (db_tenant_id) REFERENCES tenants (id) ON DELETE CASCADE;
ALTER TABLE roles DROP CONSTRAINT roles_user_id_fkey,
    ADD CONSTRAINT roles_user_id_fkey FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE;
ALTER TABLE roles DROP CONSTRAINT roles_application_id_fkey,
    ADD CONSTRAINT roles_application_id_fkey FOREIGN KEY (application_id) REFERENCES applications (id) ON DELETE CASCADE;
ALTER TABLE roles DROP CONSTRAINT roles_user_same_tenant_fkey,
    ADD CONSTRAINT roles_user_same_tenant_fkey FOREIGN KEY (user_id, db_tenant_id) REFERENCES users (id, db_tenant_id) ON DELETE CASCADE;
ALTER TABLE roles DROP CONSTRAINT roles_application_same_tenant_fkey,
    ADD CONSTRAINT roles_application_same_tenant_fkey FOREIGN KEY (application_id, db_tenant_id) REFERENCES applications (id, db_tenant_id) ON DELETE CASCADE;
