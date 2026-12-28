//! # Tenet
//!
//! `tenet` is a library for managing tenants, applications, and users for SaaS applications.
//!
//! ## Main Features
//!
//! * Multi-tenant architecture for SaaS applications
//! * User management with secure password storage
//! * Role management for different permission levels
//! * Application configuration with various storage options
//!
//! ## Examples
//!
//! ```no_run
//! use stec_tenet::{NewUser, Tenet};
//!
//! // Initialize the Tenet instance with a database connection
//! let tenet = Tenet::new("postgres://user:password@localhost/mydb".to_string());
//!
//! // Create a new tenant
//! let tenant = tenet.create_tenant("My Company".to_string()).unwrap();
//!
//! // Create a user and add it to the tenant
//! let user = NewUser::new("admin@example.com", "Admin User", "secure_password");
//! let created_user = tenant.add_user(&user).unwrap();
//! ```

// A panic in a library takes down the caller: return errors instead.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

mod application;
pub mod application_type;
mod encryption;
pub mod encryption_modes;
mod error;
mod role;
pub mod role_type;
mod storage;
pub mod storage_type;
mod tenant;
mod user;
mod validation;

mod postgresql;
mod schema;

use log::info;
use postgresql::{
    database::Pool,
    dbstorage::DbStorage,
    dbtenant::{DbTenant, DbTenantMessage},
    dbuser::DbUser,
};
use uuid::Uuid;

pub use application::*;
pub use encryption::EncryptionKey;
pub use error::*;
pub use role::*;
pub use storage::*;
pub use tenant::*;
pub use user::*;
pub use validation::{MAX_PASSWORD_LENGTH, MIN_PASSWORD_LENGTH};

/// Default database URL used when no connection string is provided.
pub static DEFAULT_DATABASE_URL: &str = "postgres://postgres:@localhost/stec_tenet";

/// Main structure for interacting with the Tenet system.
///
/// This structure is the primary entry point for working with the Tenet library.
/// It manages the database connection and provides methods for managing tenants.
///
/// Each `Tenet` instance owns its own connection pool, built from the connection
/// string it was constructed with. Creating multiple `Tenet` instances - even with
/// different connection strings, e.g. one per test - is safe: each instance talks
/// to its own database independently and instances do not interfere with each other.
///
/// # Example
///
/// ```no_run
/// use stec_tenet::Tenet;
///
/// // Initialize Tenet with a custom database connection
/// let tenet = Tenet::new("postgres://user:password@localhost/mydb".to_string());
///
/// // Create a new tenant
/// let tenant = tenet.create_tenant("My Company".to_string()).unwrap();
/// ```
#[derive(Debug, Clone)]
pub struct Tenet {
    pool: Pool,
    key: Option<EncryptionKey>,
}

impl Tenet {
    /// Creates a new Tenet instance with the specified database connection.
    ///
    /// Each call builds and returns a fresh, independent connection pool for the
    /// given connection string and runs any pending migrations against it. This
    /// is in contrast to versions prior to the fix for
    /// [issue #7](https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/7), where the
    /// connection string and pool were stored in process-wide statics: only the
    /// first `Tenet::new()` call in a process took effect, and later calls with a
    /// different connection string silently kept using the first pool.
    ///
    /// # Parameters
    ///
    /// * `connection_string` - The connection string for the database.
    ///   If empty, the default URL will be used.
    ///
    /// Migrations are serialised with a Postgres advisory lock, so many `Tenet`
    /// instances (threads, processes or pods) may be created concurrently against
    /// the same, not yet migrated database.
    ///
    /// # Panics
    ///
    /// Panics if the pool cannot be created, no connection can be obtained or the
    /// migrations fail. Use [`Tenet::try_new`] to handle these errors instead.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use stec_tenet::Tenet;
    ///
    /// let tenet = Tenet::new("postgres://user:password@localhost/mydb".to_string());
    /// ```
    pub fn new(connection_string: String) -> Self {
        Self::try_new(connection_string).expect("Unable to initialize Tenet")
    }

    /// Fallible variant of [`Tenet::new`].
    ///
    /// Returns a [`TenetError`] instead of panicking when the pool cannot be
    /// created, the database is unreachable or the migrations fail.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use stec_tenet::Tenet;
    ///
    /// match Tenet::try_new("postgres://user:password@localhost/mydb".to_string()) {
    ///     Ok(tenet) => { let _ = tenet.get_tenant_ids(); }
    ///     Err(e) => eprintln!("Tenet unavailable: {e}"),
    /// }
    /// ```
    pub fn try_new(connection_string: String) -> Result<Self, TenetError> {
        let database_url = if connection_string.is_empty() {
            info!("Database url not set, using default ConnectionString");
            DEFAULT_DATABASE_URL.to_string()
        } else {
            connection_string
        };

        let pool = postgresql::database::build_pool(&database_url)?;

        Ok(Tenet { pool, key: None })
    }

    /// Like [`Tenet::try_new`], with the key that protects storage connection
    /// strings. A key is required to store or read them. Connection strings
    /// that an earlier version stored in plain text are encrypted now.
    ///
    /// # Errors
    ///
    /// Like [`Tenet::try_new`].
    pub fn try_new_with_key(
        connection_string: String,
        key: EncryptionKey,
    ) -> Result<Self, TenetError> {
        let mut tenet = Self::try_new(connection_string)?;
        DbStorage::encrypt_plaintext(&tenet.pool, &key)?;
        tenet.key = Some(key);
        Ok(tenet)
    }

    fn handle(&self, tenant: &DbTenant) -> Tenant {
        Tenant::from_db(tenant, self.pool.clone(), self.key.clone())
    }

    /// Returns a list of all tenant IDs.
    ///
    /// # Returns
    ///
    /// A `Vec<Uuid>` containing the IDs of all tenants in the system.
    ///
    /// # Errors
    ///
    /// Returns a `TenetError` if the database cannot be queried.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use stec_tenet::Tenet;
    ///
    /// let tenet = Tenet::new("postgres://user:password@localhost/mydb".to_string());
    /// let tenant_ids = tenet.get_tenant_ids();
    /// ```
    pub fn get_tenant_ids(&self) -> Result<Vec<Uuid>, TenetError> {
        let tenants = DbTenant::find_all(&self.pool)?;
        Ok(tenants.iter().map(|t| t.id).collect())
    }

    /// Returns the tenants that have an account with this e-mail address.
    ///
    /// An address is unique within a tenant only, so one person can have an
    /// account, each with its own password, in several tenants. Use this to
    /// find the tenant for a login, and do not reveal the result to someone who
    /// has not authenticated: it tells where an address is registered.
    ///
    /// # Errors
    ///
    /// Returns a `TenetError` if the database cannot be queried. An unknown
    /// address yields an empty list.
    pub fn get_tenants_by_email(&self, email: String) -> Result<Vec<Tenant>, TenetError> {
        DbUser::find_all_by_email(&self.pool, email)?
            .iter()
            .map(|user| self.get_tenant_by_id(user.db_tenant_id))
            .collect()
    }

    /// Finds a tenant by its ID.
    ///
    /// # Parameters
    ///
    /// * `tenant_id` - The ID of the tenant to find.
    ///
    /// # Returns
    ///
    /// The tenant.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if there is no such tenant and another
    /// `TenetError` if the database cannot be queried.
    pub fn get_tenant_by_id(&self, tenant_id: uuid::Uuid) -> Result<Tenant, TenetError> {
        let db_tenant = DbTenant::find(&self.pool, tenant_id)?;
        Ok(self.handle(&db_tenant))
    }

    /// Updates the title of a tenant.
    ///
    /// # Parameters
    ///
    /// * `tenant_id` - The ID of the tenant to update.
    /// * `title` - The new title for the tenant.
    ///
    /// # Returns
    ///
    /// A `Result` with the updated `Tenant` object or a `TenetError`.
    ///
    /// # Errors
    ///
    /// Returns a `TenetError` if the update fails.
    pub fn set_tenant_title(
        &self,
        tenant_id: uuid::Uuid,
        title: String,
    ) -> Result<Tenant, TenetError> {
        let title = validation::not_blank("title", &title)?;
        let tenant_message = DbTenantMessage { title };

        let updated_tenant = DbTenant::update(&self.pool, tenant_id, tenant_message)?;

        Ok(self.handle(&updated_tenant))
    }

    /// Creates a new tenant.
    ///
    /// # Parameters
    ///
    /// * `title` - The title for the new tenant.
    ///
    /// # Returns
    ///
    /// A `Result` with the newly created `Tenant` object or a `TenetError`.
    ///
    /// # Errors
    ///
    /// Returns a `TenetError` if the creation fails.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use stec_tenet::Tenet;
    ///
    /// let tenet = Tenet::new("postgres://user:password@localhost/mydb".to_string());
    /// let tenant = tenet.create_tenant("My Company".to_string()).unwrap();
    /// ```
    pub fn create_tenant(&self, title: String) -> Result<Tenant, TenetError> {
        let title = validation::not_blank("title", &title)?;
        let tenant_message = DbTenantMessage { title };
        let created_tenant = DbTenant::create(&self.pool, tenant_message)?;

        Ok(self.handle(&created_tenant))
    }

    /// Deletes a tenant by its ID.
    ///
    /// # Parameters
    ///
    /// * `tenant_id` - The ID of the tenant to delete.
    ///
    /// # Returns
    ///
    /// A `Result` with `()` on success or a `TenetError`.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if there is no such tenant and another
    /// `TenetError` if the deletion fails.
    pub fn delete_tenant(&self, tenant_id: uuid::Uuid) -> Result<(), TenetError> {
        DbTenant::delete(&self.pool, tenant_id)
    }
}

#[cfg(test)]
mod security_tests;

#[cfg(test)]
mod isolation_tests;

#[cfg(test)]
mod update_tests;

#[cfg(test)]
mod migration_tests;

#[cfg(test)]
mod tests {
    use crate::{application_type::ApplicationType, role_type::RoleType, user::NewUser};
    use testcontainers_modules::postgres::Postgres;
    use testcontainers_modules::testcontainers::{Container, ImageExt, runners::SyncRunner};

    use super::*;
    use diesel::{Connection, PgConnection, connection::SimpleConnection};

    /// PostgreSQL version of the containers the tests start.
    const POSTGRES_TAG: &str = "16-alpine";

    fn start_postgres() -> (Container<Postgres>, String) {
        let node = Postgres::default()
            .with_tag(POSTGRES_TAG)
            .start()
            .expect("Unable to start container");
        let host = node.get_host().unwrap();
        let port = node.get_host_port_ipv4(5432).unwrap();
        let url = format!("postgres://postgres:postgres@{host}:{port}/postgres");
        (node, url)
    }

    /// Runs `test_code` against an empty database of its own.
    ///
    /// If `TENET_TEST_DATABASE_URL` names a server (URL without a database), the
    /// database is created there; otherwise a container is started for it.
    pub(crate) fn test_harness(test_code: impl Fn(String)) {
        let Ok(server) = std::env::var("TENET_TEST_DATABASE_URL") else {
            let (node, url) = start_postgres();
            test_code(url);
            node.stop().expect("Failed to stop postgres container");
            return;
        };

        let server = server.trim_end_matches('/');
        let mut admin = PgConnection::establish(&format!("{server}/postgres")).unwrap();
        let database = format!("tenet_test_{}", Uuid::new_v4().simple());
        admin
            .batch_execute(&format!("CREATE DATABASE {database}"))
            .unwrap();
        test_code(format!("{server}/{database}"));
        // A failed test leaves its database behind for inspection.
        admin
            .batch_execute(&format!("DROP DATABASE {database} WITH (FORCE)"))
            .unwrap();
    }

    /// Regression test for https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/7
    ///
    /// Previously, `Tenet::new()` stored its connection string and connection pool in
    /// process-wide `OnceLock` statics, so only the *first* `Tenet::new()` call in a
    /// process actually took effect. A second `Tenet::new()` call with a different
    /// connection string would silently keep using the first instance's pool, and
    /// stopping the first container (as this test does, mid-test) would break all
    /// later usage in the process - even of `Tenet` instances built from a perfectly
    /// valid, still-running connection string.
    #[test]
    fn multiple_tenet_instances_use_independent_pools_test() {
        let (node_a, connection_string_a) = start_postgres();
        let (node_b, connection_string_b) = start_postgres();

        // Create the first Tenet instance and a tenant in its database.
        let tenet_a = Tenet::new(connection_string_a);
        let tenant_a = tenet_a.create_tenant("Tenant A".to_string()).unwrap();

        // Creating a second Tenet instance against a *different* database must not
        // silently reuse the first instance's connection string/pool.
        let tenet_b = Tenet::new(connection_string_b);
        let tenant_b = tenet_b.create_tenant("Tenant B".to_string()).unwrap();

        // Each instance only sees the tenant created through itself.
        assert!(tenet_a.get_tenant_by_id(tenant_a.id).is_ok());
        assert!(matches!(
            tenet_a.get_tenant_by_id(tenant_b.id),
            Err(TenetError::NotFoundError)
        ));
        assert!(tenet_b.get_tenant_by_id(tenant_b.id).is_ok());
        assert!(matches!(
            tenet_b.get_tenant_by_id(tenant_a.id),
            Err(TenetError::NotFoundError)
        ));

        // Stopping the first container must not affect the second, still-running,
        // Tenet instance - this used to fail because both shared a single global pool.
        node_a.stop().expect("Failed to stop postgres container A");

        let reloaded_tenant_b = tenet_b.get_tenant_by_id(tenant_b.id).unwrap();
        assert_eq!(tenant_b.title, reloaded_tenant_b.title);

        node_b.stop().expect("Failed to stop postgres container B");
    }

    /// Regression test for https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/11
    ///
    /// Many `Tenet` instances created at once against the same fresh database
    /// used to race in `run_pending_migrations` and panic.
    #[test]
    fn concurrent_tenet_new_on_fresh_database_test() {
        test_harness(|connection_string| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    let url = connection_string.clone();
                    std::thread::spawn(move || Tenet::try_new(url).map(|_| ()))
                })
                .collect();

            for handle in handles {
                handle
                    .join()
                    .expect("thread panicked")
                    .expect("Tenet::try_new failed");
            }
        });
    }

    #[test]
    fn try_new_returns_error_for_unreachable_database_test() {
        let result = Tenet::try_new(
            "postgres://postgres:secret@127.0.0.1:1/postgres?connect_timeout=1".to_string(),
        );
        assert!(result.is_err());
    }

    #[test]
    fn create_tenant_test() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string);

            let title: String = "SomeTenantTitle".to_string();
            let tenant = tenet.create_tenant(title.clone()).unwrap();
            assert_eq!(title, tenant.title);

            let loaded_tenant = tenet.get_tenant_by_id(tenant.id).unwrap();
            assert_eq!(title, loaded_tenant.title);
        });
    }

    #[test]
    fn get_tenant_ids_test() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string);

            let precondition = tenet.get_tenant_ids().unwrap();
            assert_eq!(0, precondition.len(), "Table must be empty");

            let title: String = "SomeTenantTitle".to_string();
            let tenant_a = tenet.create_tenant(title.clone()).unwrap();
            let tenant_b = tenet.create_tenant(title.clone()).unwrap();

            let tenants = tenet.get_tenant_ids().unwrap();

            assert_eq!(2, tenants.len());
            assert!(tenants.iter().any(|t| t == &tenant_a.id));
            assert!(tenants.iter().any(|t| t == &tenant_b.id));
        });
    }

    #[test]
    fn create_user() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string);

            let tenant = tenet.create_tenant("TenantTitle".to_string()).unwrap();

            let user = NewUser {
                email_verified: true,
                ..NewUser::new(
                    "someone@something.de".to_string(),
                    "Danny Crane".to_string(),
                    "password".to_string(),
                )
            };

            let created_user = tenant.add_user(&user).unwrap();

            assert_eq!(user.full_name, created_user.full_name);
            assert_eq!(user.encryption_mode, created_user.encryption_mode);
            assert_eq!(user.email, created_user.email);
            assert_eq!(user.email_verified, created_user.email_verified);
            assert_eq!(tenant.id, created_user.db_tenant_id);

            let get_user = tenant.get_user_by_id(created_user.id).unwrap();

            assert_eq!(created_user.id, get_user.id);
        });
    }

    #[test]
    fn create_application() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string);

            let tenant = tenet.create_tenant("TenantTitle".to_string()).unwrap();

            let storage = Storage::new_json_file("some_path", tenant.id);
            let storage = tenant.add_storage(&storage).unwrap();

            let application = Application::new(ApplicationType::Shop, storage.id, tenant.id);
            let created_application = tenant.add_application(&application).unwrap();

            assert_eq!(
                application.application_type,
                created_application.application_type
            );
            assert_eq!(application.storage_id, created_application.storage_id);
            assert_eq!(application.db_tenant_id, created_application.db_tenant_id);

            let get_application = tenant
                .get_application_by_id(created_application.id)
                .unwrap();

            assert_eq!(created_application.id, get_application.id);
        });
    }

    #[test]
    fn create_role() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string);
            let tenant = tenet.create_tenant("TenantTitle".to_string()).unwrap();

            let storage = Storage::new_json_file("some_path", tenant.id);
            let storage = tenant.add_storage(&storage).unwrap();

            let application = Application::new(ApplicationType::Shop, storage.id, tenant.id);
            let created_application = tenant.add_application(&application).unwrap();

            let user = NewUser {
                email_verified: true,
                ..NewUser::new(
                    "someone@something.de".to_string(),
                    "Danny Crane".to_string(),
                    "password".to_string(),
                )
            };
            let created_user = tenant.add_user(&user).unwrap();

            let role = Role::new(
                RoleType::Administrator,
                created_user.id,
                created_application.id,
                tenant.id,
            );
            let created_role = tenant.add_role(&role).unwrap();

            assert_eq!(role.role_type, created_role.role_type);
            assert_eq!(role.user_id, created_role.user_id);
            assert_eq!(role.application_id, created_role.application_id);
            assert_eq!(role.db_tenant_id, created_role.db_tenant_id);

            let get_role = tenant.get_role_by_id(created_role.id).unwrap();

            assert_eq!(created_role.id, get_role.id);
        });
    }

    #[test]
    fn update_tenant_title() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string);

            // Create a tenant with initial title
            let initial_title = "Initial Title".to_string();
            let tenant = tenet.create_tenant(initial_title.clone()).unwrap();
            assert_eq!(initial_title, tenant.title);

            // Update the tenant title
            let new_title = "Updated Title".to_string();
            let updated_tenant = tenet
                .set_tenant_title(tenant.id, new_title.clone())
                .unwrap();

            // Verify title was updated
            assert_eq!(new_title, updated_tenant.title);

            // Fetch tenant and verify title persisted
            let fetched_tenant = tenet.get_tenant_by_id(tenant.id).unwrap();
            assert_eq!(new_title, fetched_tenant.title);
        });
    }

    #[test]
    fn delete_tenant_test() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string);

            // Create a tenant
            let tenant = tenet.create_tenant("Tenant to Delete".to_string()).unwrap();

            // Verify tenant was created
            let tenant_ids_before = tenet.get_tenant_ids().unwrap();
            assert!(tenant_ids_before.contains(&tenant.id));

            // Delete the tenant
            let delete_result = tenet.delete_tenant(tenant.id);
            assert!(delete_result.is_ok());

            // Verify tenant was deleted
            let tenant_ids_after = tenet.get_tenant_ids().unwrap();
            assert!(!tenant_ids_after.contains(&tenant.id));

            // Try to get the deleted tenant
            let deleted_tenant = tenet.get_tenant_by_id(tenant.id);
            assert!(matches!(deleted_tenant, Err(TenetError::NotFoundError)));
        });
    }

    #[test]
    fn same_email_in_several_tenants_test() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string);
            let a = tenet.create_tenant("a".to_string()).unwrap();
            let b = tenet.create_tenant("b".to_string()).unwrap();
            let email = "x@example.com".to_string();
            assert!(
                tenet
                    .get_tenants_by_email(email.clone())
                    .unwrap()
                    .is_empty()
            );

            a.add_user(&NewUser::new(&email, "X", "password-a"))
                .unwrap();
            b.add_user(&NewUser::new(&email, "X", "password-b"))
                .unwrap();

            let ids: Vec<_> = tenet
                .get_tenants_by_email("X@example.com".to_string())
                .unwrap()
                .iter()
                .map(|tenant| tenant.id)
                .collect();
            assert_eq!(2, ids.len());
            assert!(ids.contains(&a.id) && ids.contains(&b.id));

            let login = |tenant: &Tenant, password: &str| {
                tenant
                    .authenticate_user(email.clone(), password.to_string())
                    .unwrap()
                    .is_some()
            };
            assert!(login(&a, "password-a") && login(&b, "password-b"));
            assert!(!login(&a, "password-b") && !login(&b, "password-a"));
        });
    }

    #[test]
    fn role_checks_test() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string);
            let tenant = tenet.create_tenant("a".to_string()).unwrap();
            let storage = tenant
                .add_storage(&Storage::new_json_file("p", tenant.id))
                .unwrap();
            let shop = Application::new(ApplicationType::Shop, storage.id, tenant.id);
            let first = tenant.add_application(&shop).unwrap();
            let second = tenant.add_application(&shop).unwrap();
            let user = tenant
                .add_user(&NewUser::new("x@example.com", "X", "password"))
                .unwrap();
            tenant
                .add_role(&Role::new(RoleType::User, user.id, first.id, tenant.id))
                .unwrap();

            let has = |app, role| tenant.has_role(user.id, app, role).unwrap();
            assert!(has(first.id, RoleType::User));
            assert!(!has(first.id, RoleType::Administrator));
            assert!(!has(second.id, RoleType::User));
            assert_eq!(1, tenant.get_roles_for_application(first.id).unwrap().len());
            assert!(
                tenant
                    .get_roles_for_application(second.id)
                    .unwrap()
                    .is_empty()
            );

            // Another tenant sees none of it.
            let other = tenet.create_tenant("b".to_string()).unwrap();
            assert!(!other.has_role(user.id, first.id, RoleType::User).unwrap());
            assert!(
                other
                    .get_roles_for_application(first.id)
                    .unwrap()
                    .is_empty()
            );

            let admin = tenant
                .add_role(&Role::new(
                    RoleType::Administrator,
                    user.id,
                    second.id,
                    tenant.id,
                ))
                .unwrap();
            assert!(has(admin.application_id, RoleType::User));
        });
    }

    #[test]
    fn user_password_verification_test() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string);
            let tenant = tenet
                .create_tenant("Password Test Tenant".to_string())
                .unwrap();

            // Create a user with a known password
            let password = "secure_password123".to_string();
            let user = NewUser {
                email_verified: true,
                ..NewUser::new(
                    "password.test@example.com".to_string(),
                    "Password Tester".to_string(),
                    password.clone(),
                )
            };
            let created_user = tenant.add_user(&user).unwrap();

            // Verify correct password works
            let authenticated = tenant
                .authenticate_user(user.email.clone(), password.clone())
                .unwrap()
                .unwrap();
            assert_eq!(created_user.id, authenticated.id);

            // Verify incorrect password fails
            assert!(
                tenant
                    .authenticate_user(user.email.clone(), "wrong_password".to_string())
                    .unwrap()
                    .is_none()
            );
        });
    }

    #[test]
    fn get_roles_for_user_test() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string);
            let tenant = tenet.create_tenant("Role Test Tenant".to_string()).unwrap();

            // Create storage and application
            let storage = Storage::new_json_file("role_test_path", tenant.id);
            let storage = tenant.add_storage(&storage).unwrap();

            let application = Application::new(ApplicationType::Shop, storage.id, tenant.id);
            let application = tenant.add_application(&application).unwrap();

            // Create a user
            let user = NewUser {
                email_verified: true,
                ..NewUser::new(
                    "role.test@example.com".to_string(),
                    "Role Tester".to_string(),
                    "password".to_string(),
                )
            };
            let user = tenant.add_user(&user).unwrap();

            // Initially user should have no roles
            let initial_roles = tenant.get_roles_for_user(user.id).unwrap();
            assert_eq!(0, initial_roles.len());

            // Assign user an Administrator role
            let admin_role = Role::new(RoleType::Administrator, user.id, application.id, tenant.id);
            let _admin_role = tenant.add_role(&admin_role).unwrap();

            // User should now have one role
            let roles_after_admin = tenant.get_roles_for_user(user.id).unwrap();
            assert_eq!(1, roles_after_admin.len());
            assert_eq!(RoleType::Administrator, roles_after_admin[0].role_type);

            // A second role for the same application is rejected
            let user_role = Role::new(RoleType::User, user.id, application.id, tenant.id);
            assert!(matches!(
                tenant.add_role(&user_role),
                Err(TenetError::AlreadyExists(_))
            ));
            assert!(matches!(
                tenant.add_role(&admin_role),
                Err(TenetError::AlreadyExists(_))
            ));
            assert_eq!(1, tenant.get_roles_for_user(user.id).unwrap().len());
        });
    }

    #[test]
    fn database_errors_are_not_reported_as_empty_results_test() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string.clone());
            let tenant = tenet.create_tenant("a".to_string()).unwrap();
            let mut connection = PgConnection::establish(&connection_string).unwrap();
            connection
                .batch_execute("DROP TABLE roles, applications, storages, users, tenants CASCADE")
                .unwrap();

            fn failed<T>(result: Result<T, TenetError>) -> bool {
                matches!(result, Err(TenetError::DatabaseError(_)))
            }
            assert!(failed(tenet.get_tenant_ids()));
            assert!(failed(tenet.get_tenant_by_id(tenant.id)));
            assert!(failed(tenant.get_users()));
            assert!(failed(tenant.get_user_ids()));
            assert!(failed(tenant.get_applications()));
            assert!(failed(tenant.get_storages()));
            assert!(failed(tenant.get_roles()));
            assert!(failed(
                tenant.contains_username("a@example.com".to_string())
            ));
        });
    }

    #[test]
    fn duplicate_email_returns_already_exists_test() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string);
            let tenant = tenet.create_tenant("a".to_string()).unwrap();
            let user = NewUser::new("a@example.com", "A", "password");

            assert!(!tenant.contains_username(user.email.clone()).unwrap());
            tenant.add_user(&user).unwrap();
            assert!(tenant.contains_username(user.email.clone()).unwrap());
            assert!(matches!(
                tenant.add_user(&user),
                Err(TenetError::AlreadyExists(_))
            ));
        });
    }

    #[test]
    fn unknown_enum_values_return_invalid_data_test() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string.clone());
            let tenant = tenet.create_tenant("a".to_string()).unwrap();
            let storage = tenant
                .add_storage(&Storage::new_json_file("p", tenant.id))
                .unwrap();
            let application = tenant
                .add_application(&Application::new(
                    ApplicationType::Shop,
                    storage.id,
                    tenant.id,
                ))
                .unwrap();
            let user = tenant
                .add_user(&NewUser::new("a@example.com", "A", "password"))
                .unwrap();
            tenant
                .add_role(&Role::new(
                    RoleType::User,
                    user.id,
                    application.id,
                    tenant.id,
                ))
                .unwrap();

            PgConnection::establish(&connection_string)
                .unwrap()
                .batch_execute(
                    "UPDATE users SET encryption_mode = 'x';
                     UPDATE roles SET role_type = 'x';
                     UPDATE applications SET application_type = 'x';
                     UPDATE storages SET storage_type = 'x';",
                )
                .unwrap();

            fn invalid<T>(result: Result<T, TenetError>) -> bool {
                matches!(result, Err(TenetError::InvalidData(_)))
            }
            assert!(invalid(tenant.get_users()));
            assert!(invalid(tenant.get_user_by_id(user.id)));
            assert!(invalid(tenant.get_roles()));
            assert!(invalid(tenant.get_applications()));
            assert!(invalid(tenant.get_storages()));
        });
    }

    #[test]
    fn delete_populated_records_test() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string);
            let tenant = tenet.create_tenant("a".to_string()).unwrap();
            let storage = tenant
                .add_storage(&Storage::new_json_file("p", tenant.id))
                .unwrap();
            let shop = Application::new(ApplicationType::Shop, storage.id, tenant.id);
            let first = tenant.add_application(&shop).unwrap();
            let second = tenant.add_application(&shop).unwrap();
            let user = tenant
                .add_user(&NewUser::new("a@example.com", "A", "password"))
                .unwrap();
            let other = tenant
                .add_user(&NewUser::new("b@example.com", "B", "password"))
                .unwrap();
            for (user_id, application_id) in [
                (user.id, first.id),
                (other.id, second.id),
                (other.id, first.id),
            ] {
                let role = Role::new(RoleType::User, user_id, application_id, tenant.id);
                tenant.add_role(&role).unwrap();
            }

            assert!(matches!(
                tenant.delete_storage(storage.id),
                Err(TenetError::InUse)
            ));

            tenant.delete_user(user.id).unwrap();
            assert_eq!(2, tenant.get_roles().unwrap().len());
            tenant.delete_application(second.id).unwrap();
            assert_eq!(1, tenant.get_roles().unwrap().len());

            tenet.delete_tenant(tenant.id).unwrap();
            assert!(tenant.get_users().unwrap().is_empty());
            assert!(tenant.get_applications().unwrap().is_empty());
            assert!(tenant.get_storages().unwrap().is_empty());
            assert!(tenant.get_roles().unwrap().is_empty());
        });
    }

    #[test]
    fn updated_at_is_set_on_update_test() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string.clone());
            let tenant = tenet.create_tenant("a".to_string()).unwrap();
            assert!(tenant.updated_at.is_none());
            let storage = tenant
                .add_storage(&Storage::new_json_file("p", tenant.id))
                .unwrap();
            let application = tenant
                .add_application(&Application::new(
                    ApplicationType::Shop,
                    storage.id,
                    tenant.id,
                ))
                .unwrap();
            let user = tenant
                .add_user(&NewUser::new("a@example.com", "A", "password"))
                .unwrap();
            let role = tenant
                .add_role(&Role::new(
                    RoleType::User,
                    user.id,
                    application.id,
                    tenant.id,
                ))
                .unwrap();

            // A database time zone other than UTC must not shift the value.
            PgConnection::establish(&connection_string)
                .unwrap()
                .batch_execute(
                    "SET TIME ZONE 'Asia/Tokyo';
                     UPDATE tenants SET title = 'b';
                     UPDATE users SET full_name = 'b';
                     UPDATE storages SET path = 'b';
                     UPDATE applications SET storage_id = NULL;
                     UPDATE roles SET role_type = 'Administrator';",
                )
                .unwrap();

            let now = chrono::Utc::now().naive_utc();
            for updated_at in [
                tenet.get_tenant_by_id(tenant.id).unwrap().updated_at,
                tenant.get_user_by_id(user.id).unwrap().updated_at,
                tenant.get_storage_by_id(storage.id).unwrap().updated_at,
                tenant
                    .get_application_by_id(application.id)
                    .unwrap()
                    .updated_at,
                tenant.get_role_by_id(role.id).unwrap().updated_at,
            ] {
                let age = now - updated_at.expect("updated_at not set");
                assert!(age.num_minutes().abs() < 5, "{age}");
            }
        });
    }

    #[test]
    fn detached_tenant_never_connects_test() {
        let new = Tenant::new("a".to_string());
        let deserialized: Tenant =
            serde_json::from_str(&serde_json::to_string(&new).unwrap()).unwrap();

        for tenant in [new, deserialized] {
            fn detached<T>(result: Result<T, TenetError>) -> bool {
                matches!(result, Err(TenetError::NotConnected))
            }
            let id = tenant.id;
            assert!(detached(tenant.get_users()));
            assert!(detached(tenant.get_applications()));
            assert!(detached(tenant.get_storages()));
            assert!(detached(tenant.get_roles()));
            assert!(detached(tenant.delete_user(id)));
            assert!(detached(tenant.add_user(&NewUser::new(
                "a@example.com",
                "A",
                "password"
            ))));
        }
    }

    #[test]
    fn input_is_validated_and_email_case_ignored_test() {
        test_harness(|connection_string| {
            let tenet = Tenet::new(connection_string);
            fn rejected<T>(result: Result<T, TenetError>) -> bool {
                matches!(result, Err(TenetError::Validation(_)))
            }
            assert!(rejected(tenet.create_tenant(" ".to_string())));
            let tenant = tenet.create_tenant("a".to_string()).unwrap();
            assert!(rejected(tenet.set_tenant_title(tenant.id, String::new())));

            for (email, name, password) in [
                ("", "A", "password"),
                ("a@x.de", " ", "password"),
                ("a@x.de", "A", ""),
            ] {
                assert!(rejected(
                    tenant.add_user(&NewUser::new(email, name, password))
                ));
            }

            let user = tenant
                .add_user(&NewUser::new(" A@X.de ", "A", "password"))
                .unwrap();
            assert_eq!("a@x.de", user.email);
            assert!(matches!(
                tenant.add_user(&NewUser::new("a@x.DE", "B", "password")),
                Err(TenetError::AlreadyExists(_))
            ));
            assert!(tenant.contains_username("A@x.de".to_string()).unwrap());
            let login = tenant.authenticate_user("A@X.DE".to_string(), "password".to_string());
            assert!(login.unwrap().is_some());
        });
    }
}
