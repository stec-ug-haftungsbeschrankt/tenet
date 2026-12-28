-- An e-mail address is unique within a tenant, not across tenants (issue #34).
ALTER TABLE users DROP CONSTRAINT users_email_key;
DROP INDEX users_email_lower_key;

CREATE UNIQUE INDEX users_tenant_email_key ON users (db_tenant_id, lower(email));
CREATE INDEX users_email_idx ON users (email);
