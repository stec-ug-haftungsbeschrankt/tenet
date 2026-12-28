-- Set updated_at on every change (issue #28). An own function instead of
-- diesel_set_updated_at: the library stores all timestamps in UTC.
CREATE FUNCTION tenet_set_updated_at() RETURNS trigger AS $$
BEGIN
    IF NEW IS DISTINCT FROM OLD THEN
        NEW.updated_at := now() AT TIME ZONE 'utc';
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER tenet_set_updated_at BEFORE UPDATE ON tenants
    FOR EACH ROW EXECUTE PROCEDURE tenet_set_updated_at();
CREATE TRIGGER tenet_set_updated_at BEFORE UPDATE ON users
    FOR EACH ROW EXECUTE PROCEDURE tenet_set_updated_at();
CREATE TRIGGER tenet_set_updated_at BEFORE UPDATE ON storages
    FOR EACH ROW EXECUTE PROCEDURE tenet_set_updated_at();
CREATE TRIGGER tenet_set_updated_at BEFORE UPDATE ON applications
    FOR EACH ROW EXECUTE PROCEDURE tenet_set_updated_at();
CREATE TRIGGER tenet_set_updated_at BEFORE UPDATE ON roles
    FOR EACH ROW EXECUTE PROCEDURE tenet_set_updated_at();
