-- Time-based one-time passwords and their recovery codes (issue #33).
CREATE TABLE totp (
    user_id UUID PRIMARY KEY,
    db_tenant_id UUID NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    -- Encrypted with the key of the application.
    secret TEXT NOT NULL,
    confirmed BOOLEAN NOT NULL DEFAULT FALSE,
    -- Time step of the last accepted code: a code works only once.
    last_step BIGINT,
    created_at TIMESTAMP NOT NULL,
    FOREIGN KEY (user_id, db_tenant_id) REFERENCES users (id, db_tenant_id) ON DELETE CASCADE
);

CREATE TABLE recovery_codes (
    user_id UUID NOT NULL,
    db_tenant_id UUID NOT NULL REFERENCES tenants (id) ON DELETE CASCADE,
    code_hash BYTEA NOT NULL,
    PRIMARY KEY (user_id, code_hash),
    FOREIGN KEY (user_id, db_tenant_id) REFERENCES users (id, db_tenant_id) ON DELETE CASCADE
);
