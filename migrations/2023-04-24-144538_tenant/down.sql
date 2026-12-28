-- This file should undo anything in `up.sql`

-- Dependency order: users references tenants. The uuid-ossp extension stays,
-- it may be used by other objects in the database.
DROP TABLE users;

DROP TABLE tenants;
