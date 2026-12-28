-- Passkeys and security keys as a second factor (issue #33).
CREATE TABLE passkeys (
    id UUID PRIMARY KEY,
    user_id UUID NOT NULL,
    db_tenant_id UUID NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    -- One registration per key and tenant.
    credential_id BYTEA NOT NULL,
    -- The public key and counter, as JSON.
    credential TEXT NOT NULL,
    created_at TIMESTAMP NOT NULL,
    last_used_at TIMESTAMP,
    UNIQUE (db_tenant_id, credential_id),
    FOREIGN KEY (user_id, db_tenant_id) REFERENCES users (id, db_tenant_id) ON DELETE CASCADE
);
CREATE INDEX passkeys_user_idx ON passkeys (user_id);

-- The server's half of a ceremony that has been started.
CREATE TABLE webauthn_states (
    user_id UUID NOT NULL,
    db_tenant_id UUID NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    -- Hash of the login challenge; empty for a registration.
    token_hash BYTEA NOT NULL,
    state TEXT NOT NULL,
    expires_at TIMESTAMP NOT NULL,
    PRIMARY KEY (user_id, token_hash),
    FOREIGN KEY (user_id, db_tenant_id) REFERENCES users (id, db_tenant_id) ON DELETE CASCADE
);
