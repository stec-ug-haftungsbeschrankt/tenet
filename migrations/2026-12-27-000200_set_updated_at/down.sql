DROP TRIGGER tenet_set_updated_at ON tenants;
DROP TRIGGER tenet_set_updated_at ON users;
DROP TRIGGER tenet_set_updated_at ON storages;
DROP TRIGGER tenet_set_updated_at ON applications;
DROP TRIGGER tenet_set_updated_at ON roles;

DROP FUNCTION tenet_set_updated_at();
