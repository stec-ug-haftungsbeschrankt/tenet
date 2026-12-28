-- Account lifecycle (issue #33): disabling, lockout, single-use tokens, sessions.
ALTER TABLE users
    ADD COLUMN disabled BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN failed_logins INTEGER NOT NULL DEFAULT 0,
    ADD COLUMN locked_until TIMESTAMP;

-- Only hashes of tokens are stored.
CREATE TABLE user_tokens (
    id UUID PRIMARY KEY,
    purpose TEXT NOT NULL,
    token_hash BYTEA NOT NULL UNIQUE,
    created_at TIMESTAMP NOT NULL,
    expires_at TIMESTAMP NOT NULL,
    user_id UUID NOT NULL,
    db_tenant_id UUID NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    FOREIGN KEY (user_id, db_tenant_id) REFERENCES users (id, db_tenant_id) ON DELETE CASCADE
);
CREATE INDEX user_tokens_user_idx ON user_tokens (user_id, purpose);

CREATE TABLE sessions (
    id UUID PRIMARY KEY,
    token_hash BYTEA NOT NULL UNIQUE,
    created_at TIMESTAMP NOT NULL,
    expires_at TIMESTAMP NOT NULL,
    user_id UUID NOT NULL,
    db_tenant_id UUID NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    FOREIGN KEY (user_id, db_tenant_id) REFERENCES users (id, db_tenant_id) ON DELETE CASCADE
);
CREATE INDEX sessions_user_idx ON sessions (user_id);
