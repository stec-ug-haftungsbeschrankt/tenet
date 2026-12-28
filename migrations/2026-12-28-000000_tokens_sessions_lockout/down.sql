DROP TABLE sessions;
DROP TABLE user_tokens;
ALTER TABLE users DROP COLUMN disabled, DROP COLUMN failed_logins, DROP COLUMN locked_until;
