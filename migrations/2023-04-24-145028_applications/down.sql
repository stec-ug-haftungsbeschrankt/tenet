-- This file should undo anything in `up.sql`

-- Dependency order: applications references storages.
DROP TABLE applications;

DROP TABLE storages;
