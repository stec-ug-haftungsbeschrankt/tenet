use chrono::{Utc, NaiveDateTime};

use crate::{
    error::TenetError,
    postgresql::database::Pool,
    user::{NewUser, User},
    postgresql::{dbtenant::DbTenant, dbuser::{DbUser, DbUserMessage},
    dbapplication::{DbApplication, DbApplicationMessage},
    dbrole::{DbRole, DbRoleMessage},
    dbstorage::{DbStorage, DbStorageMessage}},
    Application,
    Role,
    Storage
};


#[derive(Debug, Clone, serde_derive::Serialize, serde_derive::Deserialize)]
pub struct Tenant {
    pub id: uuid::Uuid,
    pub title: String,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
    #[serde(skip, default = "disconnected_pool")]
    pub(crate) pool: Pool
}

fn disconnected_pool() -> Pool {
    Pool::builder().build_unchecked(diesel::r2d2::ConnectionManager::new(""))
}

impl Tenant {
    pub(crate) fn from_db(value: &DbTenant, pool: Pool) -> Self {
        Tenant {
            id: value.id,
            title: value.title.clone(),
            created_at: value.created_at,
            updated_at: value.updated_at,
            pool
        }
    }
}

impl Tenant {
    /// Creates a transient, unsaved `Tenant` value not yet associated with any database.
    ///
    /// This value is not connected to a database, so calling any of `Tenant`'s
    /// methods that read or write data will fail. Obtain a usable `Tenant` from
    /// `Tenet::create_tenant`, `Tenet::get_tenant_by_id`, or similar lookup methods.
    pub fn new(title: String) -> Self {
        Tenant {
            id: uuid::Uuid::new_v4(),
            title,
            created_at: Utc::now().naive_utc(),
            updated_at: None,
            pool: disconnected_pool()
        }
    }

    /* Users */
    /// Returns all users of this tenant.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::InvalidData`] if a stored value is unknown, and
    /// another [`TenetError`] if the database query fails.
    pub fn get_users(&self) -> Result<Vec<User>, TenetError> {
        DbUser::find_by_tenant(&self.pool, self.id)?.iter().map(User::try_from).collect()
    }

    pub fn get_user_ids(&self) -> Vec<uuid::Uuid> {
        if let Ok(users) = DbUser::find_by_tenant(&self.pool, self.id) {
            return users.iter().map(|u| u.id).collect();
        }
        Vec::new()
    }

    /// Creates a user in this tenant and stores the Argon2 hash of its password.
    pub fn add_user(&self, user: &NewUser) -> Result<User, TenetError> {
        let user_message = DbUserMessage {
            email: user.email.clone(),
            email_verified: user.email_verified,
            password: user.password.clone(),
            encryption_mode: user.encryption_mode.to_string(),
            full_name: user.full_name.clone(),
            db_tenant_id: Some(self.id)
        };
        let created_user = DbUser::create(&self.pool, user_message)?;

        User::try_from(&created_user)
    }

    pub fn get_user_by_id(&self, user_id: uuid::Uuid) -> Result<User, TenetError> {
        let user = DbUser::find(&self.pool, self.id, user_id)?;
        User::try_from(&user)
    }

    /// Deletes a user of this tenant.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if this tenant has no such user.
    pub fn delete_user(&self, user_id: uuid::Uuid) -> Result<(), TenetError> {
        DbUser::delete(&self.pool, self.id, user_id)
    }

    pub fn contains_username(&self, username: String) -> bool {
        DbUser::find_by_tenant_and_email(&self.pool, self.id, username).is_ok()
    }

    /// Marks the e-mail address of a user of this tenant as verified.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if this tenant has no such user.
    pub fn set_user_verified(&self, user_id: uuid::Uuid) -> Result<(), TenetError> {
        DbUser::set_verified(&self.pool, self.id, user_id)
    }

    /// Returns the user if the password matches, without its password hash.
    pub fn authenticate_user(&self, username: String, password: String) -> Option<User> {
        if let Ok(user) = DbUser::find_by_tenant_and_email(&self.pool, self.id, username) {
            if let Ok(verified) = user.verify_password(&password) {
                if verified {
                    return User::try_from(&user).ok()
                }
            }
        }
        None
    }

    /* Applications */
    /// Returns all applications of this tenant.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::InvalidData`] if a stored value is unknown, and
    /// another [`TenetError`] if the database query fails.
    pub fn get_applications(&self) -> Result<Vec<Application>, TenetError> {
        DbApplication::find_by_tenant(&self.pool, self.id)?.iter().map(Application::try_from).collect()
    }

    pub fn get_application_by_id(&self, application_id: uuid::Uuid) -> Result<Application, TenetError> {
        let application = DbApplication::find(&self.pool, self.id, application_id)?;
        Application::try_from(&application)
    }

    /// Creates an application in this tenant.
    ///
    /// `id`, timestamps and `db_tenant_id` of the passed value are ignored.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if `storage_id` is not a storage of this tenant.
    pub fn add_application(&self, application: &Application) -> Result<Application, TenetError> {
        if let Some(storage_id) = application.storage_id {
            DbStorage::find(&self.pool, self.id, storage_id)?;
        }

        let application_message = DbApplicationMessage {
            application_type: application.application_type.to_string(),
            storage_id: application.storage_id,
            db_tenant_id: Some(self.id)
        };
        let created_application = DbApplication::create(&self.pool, application_message)?;

        Application::try_from(&created_application)
    }

    /// Deletes a application of this tenant.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if this tenant has no such application.
    pub fn delete_application(&self, application_id: uuid::Uuid) -> Result<(), TenetError> {
        DbApplication::delete(&self.pool, self.id, application_id)
    }

    /* Storage */
    /// Returns all storages of this tenant.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::InvalidData`] if a stored value is unknown, and
    /// another [`TenetError`] if the database query fails.
    pub fn get_storages(&self) -> Result<Vec<Storage>, TenetError> {
        DbStorage::find_by_tenant(&self.pool, self.id)?.iter().map(Storage::try_from).collect()
    }

    pub fn get_storage_by_id(&self, storage_id: uuid::Uuid) -> Result<Storage, TenetError> {
        let storage = DbStorage::find(&self.pool, self.id, storage_id)?;
        Storage::try_from(&storage)
    }

    /// Creates a storage in this tenant.
    ///
    /// `id`, timestamps and `db_tenant_id` of the passed value are ignored.
    pub fn add_storage(&self, storage: &Storage) -> Result<Storage, TenetError> {
        let storage_message = DbStorageMessage {
            storage_type: storage.storage_type.to_string(),
            path: storage.path.clone(),
            connection_string: storage.connection_string.clone(),
            schema: storage.schema.clone(),
            table_prefix: storage.table_prefix.clone(),
            db_tenant_id: Some(self.id)
        };
        let created_storage = DbStorage::create(&self.pool, storage_message)?;

        Storage::try_from(&created_storage)
    }

    /// Deletes a storage of this tenant.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if this tenant has no such storage.
    pub fn delete_storage(&self, storage_id: uuid::Uuid) -> Result<(), TenetError> {
        DbStorage::delete(&self.pool, self.id, storage_id)
    }

    /* Roles */
    /// Returns all roles of this tenant.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::InvalidData`] if a stored value is unknown, and
    /// another [`TenetError`] if the database query fails.
    pub fn get_roles(&self) -> Result<Vec<Role>, TenetError> {
        DbRole::find_by_tenant(&self.pool, self.id)?.iter().map(Role::try_from).collect()
    }

    pub fn get_role_by_id(&self, role_id: uuid::Uuid) -> Result<Role, TenetError> {
        let role = DbRole::find(&self.pool, self.id, role_id)?;
        Role::try_from(&role)
    }

    /// Creates a role in this tenant.
    ///
    /// `id`, timestamps and `db_tenant_id` of the passed value are ignored.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if `user_id` or `application_id`
    /// does not belong to this tenant.
    pub fn add_role(&self, role: &Role) -> Result<Role, TenetError> {
        if let Some(user_id) = role.user_id {
            DbUser::find(&self.pool, self.id, user_id)?;
        }
        if let Some(application_id) = role.application_id {
            DbApplication::find(&self.pool, self.id, application_id)?;
        }

        let role_message = DbRoleMessage {
            role_type: role.role_type.to_string(),
            user_id: role.user_id,
            application_id: role.application_id,
            db_tenant_id: Some(self.id)
        };
        let created_role = DbRole::create(&self.pool, role_message)?;

        Role::try_from(&created_role)
    }

    /// Deletes a role of this tenant.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if this tenant has no such role.
    pub fn delete_role(&self, role_id: uuid::Uuid) -> Result<(), TenetError> {
        DbRole::delete(&self.pool, self.id, role_id)
    }

    pub fn get_roles_for_user(&self, user_id: uuid::Uuid) -> Result<Vec<Role>, TenetError> {
        let user_roles = DbRole::find_by_user(&self.pool, self.id, user_id)?;

        user_roles.iter().map(Role::try_from).collect()
    }
}
