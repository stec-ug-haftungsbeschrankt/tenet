-- Fails if an address is used in several tenants.
DROP INDEX users_email_idx;
DROP INDEX users_tenant_email_key;

CREATE UNIQUE INDEX users_email_lower_key ON users (lower(email));
ALTER TABLE users ADD CONSTRAINT users_email_key UNIQUE (email);
