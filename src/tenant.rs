use crate::time::utc_now;
use crate::{
    Application, Authentication, EncryptionKey, LockoutPolicy, Page, Role, Storage, StorageBackend,
    backend,
    error::TenetError,
    postgresql::database::Pool,
    postgresql::{
        dbapplication::{DbApplication, DbApplicationMessage},
        dbrole::{DbRole, DbRoleMessage},
        dbstorage::{DbStorage, DbStorageMessage},
        dbtenant::DbTenant,
        dbuser::{DbUser, DbUserMessage},
    },
    postgresql::{dbsession, dbtoken},
    role_type::RoleType,
    token,
    user::{NewUser, User},
    validation,
};
use jiff::civil::DateTime;

#[derive(Debug, Clone, serde_derive::Serialize, serde_derive::Deserialize)]
/// A tenant, and the handle for everything that belongs to it.
///
/// Obtain it from a [`crate::Tenet`]. All methods are limited to this tenant.
pub struct Tenant {
    /// Identifier, assigned when the record is stored.
    pub id: uuid::Uuid,
    /// The name of the tenant; not unique.
    pub title: String,
    /// When the record was created (UTC).
    #[serde(serialize_with = "crate::time::serialize")]
    pub created_at: DateTime,
    /// When the record last changed (UTC).
    #[serde(serialize_with = "crate::time::serialize_option")]
    pub updated_at: Option<DateTime>,
    #[serde(skip)]
    pub(crate) pool: Option<Pool>,
    #[serde(skip)]
    pub(crate) key: Option<EncryptionKey>,
    #[serde(skip)]
    pub(crate) lockout: Option<LockoutPolicy>,
    #[serde(skip)]
    pub(crate) backend: Option<std::sync::Arc<dyn StorageBackend>>,
    #[cfg(feature = "webauthn")]
    #[serde(skip)]
    pub(crate) webauthn: Option<std::sync::Arc<webauthn_rs::Webauthn>>,
}

impl Tenant {
    pub(crate) fn from_db(
        value: &DbTenant,
        pool: Pool,
        key: Option<EncryptionKey>,
        lockout: Option<LockoutPolicy>,
    ) -> Self {
        Tenant {
            id: value.id,
            title: value.title.clone(),
            created_at: value.created_at,
            updated_at: value.updated_at,
            pool: Some(pool),
            key,
            lockout,
            backend: None,
            #[cfg(feature = "webauthn")]
            webauthn: None,
        }
    }
}

impl Tenant {
    /// The pool of the `Tenet` this handle came from.
    pub(crate) fn pool(&self) -> Result<&Pool, TenetError> {
        self.pool.as_ref().ok_or(TenetError::NotConnected)
    }

    /// Creates a transient, unsaved `Tenant` value not yet associated with any database.
    ///
    /// This value is not connected to a database, so all of `Tenant`'s methods
    /// that read or write data return [`TenetError::NotConnected`]. The same is
    /// true for a deserialized `Tenant`. Obtain a usable `Tenant` from
    /// `Tenet::create_tenant`, `Tenet::get_tenant_by_id`, or similar lookup methods.
    pub fn new(title: String) -> Self {
        Tenant {
            id: uuid::Uuid::new_v4(),
            title,
            created_at: utc_now(),
            updated_at: None,
            pool: None,
            key: None,
            lockout: None,
            backend: None,
            #[cfg(feature = "webauthn")]
            webauthn: None,
        }
    }

    /* Users */
    /// The users of this tenant, oldest first.
    pub async fn get_users(&self) -> Result<Vec<User>, TenetError> {
        self.users(None).await
    }

    /// Like [`Tenant::get_users`], but only the given page.
    pub async fn get_users_page(&self, page: Page) -> Result<Vec<User>, TenetError> {
        self.users(Some(page)).await
    }

    async fn users(&self, page: Option<Page>) -> Result<Vec<User>, TenetError> {
        let rows = DbUser::find_by_tenant(self.pool()?, self.id, page).await?;
        rows.iter().map(User::try_from).collect()
    }

    /// The IDs of the users of this tenant.
    pub async fn get_user_ids(&self) -> Result<Vec<uuid::Uuid>, TenetError> {
        let users = DbUser::find_by_tenant(self.pool()?, self.id, None).await?;
        Ok(users.iter().map(|u| u.id).collect())
    }

    /// Creates a user in this tenant and stores the Argon2 hash of its password.
    ///
    /// The e-mail address is stored trimmed and in lower case.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::Validation`] for an implausible e-mail address, an
    /// empty name or a password outside [`crate::MIN_PASSWORD_LENGTH`] to
    /// [`crate::MAX_PASSWORD_LENGTH`], and [`TenetError::AlreadyExists`] if the
    /// address is taken.
    pub async fn add_user(&self, user: &NewUser) -> Result<User, TenetError> {
        validation::password(&user.password)?;
        let user_message = DbUserMessage {
            email: validation::email(&user.email)?,
            email_verified: user.email_verified,
            password: user.password.clone(),
            encryption_mode: user.password_hash_algorithm.to_string(),
            full_name: validation::not_blank("full name", &user.full_name)?,
            db_tenant_id: self.id,
        };
        let created_user = DbUser::create(self.pool()?, user_message).await?;

        User::try_from(&created_user)
    }

    /// The user with this ID.
    ///
    /// # Errors
    ///
    /// [`TenetError::NotFoundError`] if this tenant has no such user.
    pub async fn get_user_by_id(&self, user_id: uuid::Uuid) -> Result<User, TenetError> {
        let user = DbUser::find(self.pool()?, self.id, user_id).await?;
        User::try_from(&user)
    }

    /// Deletes a user of this tenant.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if this tenant has no such user.
    pub async fn delete_user(&self, user_id: uuid::Uuid) -> Result<(), TenetError> {
        DbUser::delete(self.pool()?, self.id, user_id).await
    }

    /// Whether a user of this tenant has this e-mail address.
    pub async fn contains_username(&self, username: String) -> Result<bool, TenetError> {
        match DbUser::find_by_tenant_and_email(self.pool()?, self.id, username).await {
            Ok(_) => Ok(true),
            Err(TenetError::NotFoundError) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Marks the e-mail address of a user of this tenant as verified.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if this tenant has no such user.
    pub async fn set_user_verified(&self, user_id: uuid::Uuid) -> Result<(), TenetError> {
        DbUser::set_verified(self.pool()?, self.id, user_id).await
    }

    /// Checks a password. A wrong password and an unknown user are both
    /// [`Authentication::Rejected`], after about the same time. A user with a
    /// second factor is not logged in yet, see [`Authentication`].
    ///
    /// Repeated failures lock the account, see [`LockoutPolicy`]; a locked or
    /// disabled account yields `None`. Also rate-limit per source address.
    ///
    /// # Errors
    ///
    /// Returns a `TenetError` if the credentials could not be checked, for
    /// example because the database is unreachable.
    pub async fn authenticate_user(
        &self,
        username: String,
        password: String,
    ) -> Result<Authentication, TenetError> {
        let pool = self.pool()?;
        // Cannot be anyone's password; do not spend time hashing it.
        if password.len() > validation::MAX_PASSWORD_LENGTH {
            return Ok(Authentication::Rejected);
        }
        let user = match DbUser::find_by_tenant_and_email(pool, self.id, username).await {
            Ok(user) => user,
            Err(TenetError::NotFoundError) => {
                // Do the same work as for a known user, so the response time
                // does not reveal which accounts exist.
                DbUser::spend_verification_time(&password).await?;
                return Ok(Authentication::Rejected);
            }
            Err(error) => return Err(error),
        };

        if !self.check_password(&user, &password).await? {
            return Ok(Authentication::Rejected);
        }
        // The login succeeded, so a failed upgrade must not reject it.
        if user.needs_rehash()
            && let Err(error) = user.rehash(pool, &password).await
        {
            log::warn!("Could not upgrade password hash: {error}");
        }
        if self.has_second_factor(user.id).await? {
            return Ok(Authentication::SecondFactorRequired {
                user_id: user.id,
                challenge: self.second_factor_challenge(user.id).await?,
            });
        }
        User::try_from(&user).map(Authentication::Authenticated)
    }

    /// Verifies the password and keeps count of failures. `false` for locked
    /// and disabled accounts, after doing the same work as for others.
    async fn check_password(&self, user: &DbUser, password: &str) -> Result<bool, TenetError> {
        let verified = user.verify_password(password).await?;
        if user.disabled || user.is_locked() {
            return Ok(false);
        }
        if !verified {
            self.record_failure(user).await?;
        } else if (user.failed_logins > 0 || user.locked_until.is_some())
            // With a second factor only that resets the count: otherwise
            // knowing the password would allow unlimited guesses of codes.
            && !self.has_second_factor(user.id).await?
        {
            DbUser::clear_failures(self.pool()?, self.id, user.id).await?;
        }
        Ok(verified)
    }

    /// Counts a failed attempt towards the lockout.
    pub(crate) async fn record_failure(&self, user: &DbUser) -> Result<(), TenetError> {
        if let Some(policy) = self.lockout {
            let max = i32::try_from(policy.max_attempts).unwrap_or(i32::MAX);
            let until = token::expiry(policy.duration)?;
            DbUser::record_failure(self.pool()?, user.id, max, until).await?;
        }
        Ok(())
    }

    /// Changes the password of a user who knows the current one.
    ///
    /// Failures count towards the lockout, and success ends all sessions.
    ///
    /// # Errors
    ///
    /// [`TenetError::InvalidCredentials`] if `current` is wrong,
    /// [`TenetError::Validation`] if `new` is not acceptable and
    /// [`TenetError::NotFoundError`] if this tenant has no such user.
    pub async fn change_password(
        &self,
        user_id: uuid::Uuid,
        current: &str,
        new: &str,
    ) -> Result<(), TenetError> {
        let user = DbUser::find(self.pool()?, self.id, user_id).await?;
        if current.len() > validation::MAX_PASSWORD_LENGTH
            || !self.check_password(&user, current).await?
        {
            return Err(TenetError::InvalidCredentials);
        }
        self.reset_password(user_id, new).await
    }

    /// Sets a new password without knowing the current one. The caller must
    /// have established that this is allowed.
    ///
    /// # Errors
    ///
    /// Like [`Tenant::change_password`].
    pub async fn reset_password(&self, user_id: uuid::Uuid, new: &str) -> Result<(), TenetError> {
        validation::password(new)?;
        let pool = self.pool()?;
        DbUser::set_password(pool, self.id, user_id, new).await?;
        DbUser::clear_failures(pool, self.id, user_id).await?;
        dbsession::delete_for_user(pool, self.id, user_id).await?;
        dbtoken::delete_for_user(pool, user_id).await
    }

    /// Changes the profile (the full name) of a user.
    pub async fn update_user_profile(
        &self,
        user_id: uuid::Uuid,
        full_name: &str,
    ) -> Result<User, TenetError> {
        let full_name = validation::not_blank("full name", full_name)?;
        let user = DbUser::set_full_name(self.pool()?, self.id, user_id, &full_name).await?;
        User::try_from(&user)
    }

    /// Changes the e-mail address of a user. A new address is unverified.
    ///
    /// # Errors
    ///
    /// [`TenetError::AlreadyExists`] if another user of this tenant has it.
    pub async fn change_email(&self, user_id: uuid::Uuid, email: &str) -> Result<User, TenetError> {
        let email = validation::email(email)?;
        let user = DbUser::set_email(self.pool()?, self.id, user_id, &email).await?;
        if !user.email_verified {
            // Tokens sent to the old address must not verify the new one.
            dbtoken::delete_for_user(self.pool()?, user.id).await?;
        }
        User::try_from(&user)
    }

    /* Applications */
    /// The applications of this tenant, oldest first.
    pub async fn get_applications(&self) -> Result<Vec<Application>, TenetError> {
        self.applications(None).await
    }

    /// Like [`Tenant::get_applications`], but only the given page.
    pub async fn get_applications_page(&self, page: Page) -> Result<Vec<Application>, TenetError> {
        self.applications(Some(page)).await
    }

    async fn applications(&self, page: Option<Page>) -> Result<Vec<Application>, TenetError> {
        let rows = DbApplication::find_by_tenant(self.pool()?, self.id, page).await?;
        rows.iter().map(Application::try_from).collect()
    }

    /// The application with this ID.
    ///
    /// # Errors
    ///
    /// [`TenetError::NotFoundError`] if this tenant has no such application.
    pub async fn get_application_by_id(
        &self,
        application_id: uuid::Uuid,
    ) -> Result<Application, TenetError> {
        let application = DbApplication::find(self.pool()?, self.id, application_id).await?;
        Application::try_from(&application)
    }

    /// Creates an application in this tenant.
    ///
    /// `id`, timestamps and `db_tenant_id` of the passed value are ignored.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if `storage_id` is not a storage of this tenant.
    pub async fn add_application(
        &self,
        application: &Application,
    ) -> Result<Application, TenetError> {
        if let Some(storage_id) = application.storage_id {
            DbStorage::find(self.pool()?, self.id, storage_id).await?;
        }

        let application_message = DbApplicationMessage {
            application_type: application.application_type.to_string(),
            storage_id: application.storage_id,
            db_tenant_id: self.id,
        };
        let created_application = DbApplication::create(self.pool()?, application_message).await?;

        Application::try_from(&created_application)
    }

    /// Stores `application_type` and `storage_id` of the application with the
    /// same `id`.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if the application or the storage
    /// does not belong to this tenant.
    pub async fn update_application(
        &self,
        application: &Application,
    ) -> Result<Application, TenetError> {
        if let Some(storage_id) = application.storage_id {
            DbStorage::find(self.pool()?, self.id, storage_id).await?;
        }
        let message = DbApplicationMessage {
            application_type: application.application_type.to_string(),
            storage_id: application.storage_id,
            db_tenant_id: self.id,
        };
        let updated = DbApplication::update(self.pool()?, self.id, application.id, message).await?;
        Application::try_from(&updated)
    }

    /// Deletes a application of this tenant.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if this tenant has no such application.
    pub async fn delete_application(&self, application_id: uuid::Uuid) -> Result<(), TenetError> {
        DbApplication::delete(self.pool()?, self.id, application_id).await
    }

    /* Storage */
    fn storage(&self, row: &DbStorage) -> Result<Storage, TenetError> {
        Storage::from_db(row, self.key.as_ref())
    }

    /// The storages of this tenant, oldest first.
    pub async fn get_storages(&self) -> Result<Vec<Storage>, TenetError> {
        self.storages(None).await
    }

    /// Like [`Tenant::get_storages`], but only the given page.
    pub async fn get_storages_page(&self, page: Page) -> Result<Vec<Storage>, TenetError> {
        self.storages(Some(page)).await
    }

    async fn storages(&self, page: Option<Page>) -> Result<Vec<Storage>, TenetError> {
        let rows = DbStorage::find_by_tenant(self.pool()?, self.id, page).await?;
        rows.iter().map(|row| self.storage(row)).collect()
    }

    /// The storage with this ID.
    ///
    /// # Errors
    ///
    /// [`TenetError::NotFoundError`] if this tenant has no such storage.
    pub async fn get_storage_by_id(&self, storage_id: uuid::Uuid) -> Result<Storage, TenetError> {
        let storage = DbStorage::find(self.pool()?, self.id, storage_id).await?;
        self.storage(&storage)
    }

    /// Creates a storage in this tenant.
    ///
    /// `id`, timestamps and `db_tenant_id` of the passed value are ignored.
    ///
    /// # Errors
    ///
    /// A connection string is stored encrypted, which needs a key, see
    /// [`crate::Tenet::try_new_with_key`]. Without one, adding or reading such a
    /// storage returns [`TenetError::EncryptionKeyRequired`].
    pub async fn add_storage(&self, storage: &Storage) -> Result<Storage, TenetError> {
        backend::validate(storage)?;
        let storage_message = DbStorageMessage {
            storage_type: storage.storage_type.to_string(),
            path: storage.path.clone(),
            connection_string: storage.connection_string.clone(),
            schema: storage.schema.clone(),
            table_prefix: storage.table_prefix.clone(),
            db_tenant_id: self.id,
        };
        let created_storage =
            DbStorage::create(self.pool()?, self.key.as_ref(), storage_message).await?;

        self.storage(&created_storage)
    }

    /// Stores the type and settings of the storage with the same `id`.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if this tenant has no such storage.
    pub async fn update_storage(&self, storage: &Storage) -> Result<Storage, TenetError> {
        backend::validate(storage)?;
        let message = DbStorageMessage {
            storage_type: storage.storage_type.to_string(),
            path: storage.path.clone(),
            connection_string: storage.connection_string.clone(),
            schema: storage.schema.clone(),
            table_prefix: storage.table_prefix.clone(),
            db_tenant_id: self.id,
        };
        let updated = DbStorage::update(
            self.pool()?,
            self.key.as_ref(),
            self.id,
            storage.id,
            message,
        )
        .await?;
        self.storage(&updated)
    }

    /// Creates what the storage describes, using the configured
    /// [`StorageBackend`]. Safe to repeat; nothing is ever deleted.
    ///
    /// # Errors
    ///
    /// [`TenetError::NotFoundError`] if this tenant has no such storage,
    /// [`TenetError::Validation`] if the record or its path is not acceptable,
    /// and whatever creating it fails with.
    pub async fn provision_storage(&self, storage_id: uuid::Uuid) -> Result<(), TenetError> {
        let storage = self.get_storage_by_id(storage_id).await?;
        let backend = self.backend.as_ref().ok_or(TenetError::NotConnected)?;
        backend.provision(&storage).await
    }

    /// Deletes a storage of this tenant.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if this tenant has no such storage and
    /// [`TenetError::InUse`] if an application still uses it.
    pub async fn delete_storage(&self, storage_id: uuid::Uuid) -> Result<(), TenetError> {
        DbStorage::delete(self.pool()?, self.id, storage_id).await
    }

    /* Roles */
    /// Whether the user has at least the role `minimum` for the application.
    /// `false` as well if this tenant has no such user or application.
    pub async fn has_role(
        &self,
        user_id: uuid::Uuid,
        application_id: uuid::Uuid,
        minimum: RoleType,
    ) -> Result<bool, TenetError> {
        let roles = self.get_roles_for_user(user_id).await?;
        Ok(roles
            .iter()
            .any(|role| role.application_id == application_id && role.role_type >= minimum))
    }

    /// The role assignments for an application of this tenant.
    pub async fn get_roles_for_application(
        &self,
        application_id: uuid::Uuid,
    ) -> Result<Vec<Role>, TenetError> {
        let rows = DbRole::find_by_application(self.pool()?, self.id, application_id).await?;
        rows.iter().map(Role::try_from).collect()
    }

    /// The role assignments of this tenant, oldest first.
    pub async fn get_roles(&self) -> Result<Vec<Role>, TenetError> {
        self.roles(None).await
    }

    /// Like [`Tenant::get_roles`], but only the given page.
    pub async fn get_roles_page(&self, page: Page) -> Result<Vec<Role>, TenetError> {
        self.roles(Some(page)).await
    }

    async fn roles(&self, page: Option<Page>) -> Result<Vec<Role>, TenetError> {
        let rows = DbRole::find_by_tenant(self.pool()?, self.id, page).await?;
        rows.iter().map(Role::try_from).collect()
    }

    /// The role assignment with this ID.
    ///
    /// # Errors
    ///
    /// [`TenetError::NotFoundError`] if this tenant has no such role.
    pub async fn get_role_by_id(&self, role_id: uuid::Uuid) -> Result<Role, TenetError> {
        let role = DbRole::find(self.pool()?, self.id, role_id).await?;
        Role::try_from(&role)
    }

    /// Creates a role in this tenant.
    ///
    /// `id`, timestamps and `db_tenant_id` of the passed value are ignored.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if `user_id` or `application_id`
    /// does not belong to this tenant, and [`TenetError::AlreadyExists`] if the
    /// user already has a role for the application.
    pub async fn add_role(&self, role: &Role) -> Result<Role, TenetError> {
        DbUser::find(self.pool()?, self.id, role.user_id).await?;
        DbApplication::find(self.pool()?, self.id, role.application_id).await?;

        let role_message = DbRoleMessage {
            role_type: role.role_type.to_string(),
            user_id: role.user_id,
            application_id: role.application_id,
            db_tenant_id: self.id,
        };
        let created_role = DbRole::create(self.pool()?, role_message).await?;

        Role::try_from(&created_role)
    }

    /// Changes the role type of an assignment.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if this tenant has no such role.
    pub async fn set_role(
        &self,
        role_id: uuid::Uuid,
        role_type: RoleType,
    ) -> Result<Role, TenetError> {
        let role = DbRole::find(self.pool()?, self.id, role_id).await?;
        let message = DbRoleMessage {
            role_type: role_type.to_string(),
            user_id: role.user_id,
            application_id: role.application_id,
            db_tenant_id: self.id,
        };
        let updated = DbRole::update(self.pool()?, self.id, role_id, message).await?;
        Role::try_from(&updated)
    }

    /// Deletes a role of this tenant.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if this tenant has no such role.
    pub async fn delete_role(&self, role_id: uuid::Uuid) -> Result<(), TenetError> {
        DbRole::delete(self.pool()?, self.id, role_id).await
    }

    /// The roles of a user, at most one per application.
    pub async fn get_roles_for_user(&self, user_id: uuid::Uuid) -> Result<Vec<Role>, TenetError> {
        let user_roles = DbRole::find_by_user(self.pool()?, self.id, user_id).await?;

        user_roles.iter().map(Role::try_from).collect()
    }
}
