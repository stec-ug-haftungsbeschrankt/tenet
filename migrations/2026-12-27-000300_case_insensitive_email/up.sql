-- E-mail addresses are compared without regard to case (issue #29).

-- Addresses that differ only in case or surrounding space belong to accounts
-- that have to be merged or renamed by hand.
DO $$
DECLARE
    duplicates BIGINT;
BEGIN
    SELECT count(*) INTO duplicates FROM (
        SELECT lower(btrim(email)) FROM users GROUP BY 1 HAVING count(*) > 1
    ) d;

    IF duplicates > 0 THEN
        RAISE EXCEPTION 'tenet: % e-mail addresses are registered more than once when case is ignored. Resolve them before upgrading, see CHANGELOG.md.', duplicates;
    END IF;
END $$;

UPDATE users SET email = lower(btrim(email)) WHERE email <> lower(btrim(email));

CREATE UNIQUE INDEX users_email_lower_key ON users (lower(email));
