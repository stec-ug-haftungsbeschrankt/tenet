//! # Tenet
//!
//! `tenet` is a library for managing tenants, applications, and users for SaaS applications.
//!
//! ## Main Features
//!
//! * Multi-tenant architecture for SaaS applications
//! * User management with secure password storage
//! * Role management for different permission levels
//! * A registry of applications and their storage, which can also be provisioned
//!
//! ## Examples
//!
//! ```no_run
//! # async fn example() -> Result<(), stec_tenet::TenetError> {
//! use stec_tenet::{NewUser, Tenet};
//!
//! let tenet = Tenet::try_new("postgres://user:password@localhost/mydb".to_string()).await?;
//! let tenant = tenet.create_tenant("My Company".to_string()).await?;
//!
//! let user = NewUser::new("admin@example.com", "Admin User", "secure_password");
//! let created_user = tenant.add_user(&user).await?;
//! # Ok(())
//! # }
//! ```

#![warn(missing_docs)]
// A panic in a library takes down the caller: return errors instead.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

mod accounts;
mod application;
/// The kinds of applications.
pub mod application_type;
mod backend;
mod builder;
mod encryption;
mod error;
mod mfa;
mod page;
#[cfg(feature = "webauthn")]
mod passkey;
/// Password hash algorithms.
pub mod password_hash_algorithm;
mod role;
/// Permission levels.
pub mod role_type;
mod storage;
/// Kinds of storage.
pub mod storage_type;
mod tenant;
mod time;
mod token;
mod user;
mod validation;

mod postgresql;
mod schema;

use postgresql::{
    database::Pool,
    dbstorage::DbStorage,
    dbtenant::{DbTenant, DbTenantMessage},
    dbuser::DbUser,
};
use uuid::Uuid;

pub use accounts::{LockoutPolicy, Session};
pub use application::*;
pub use backend::{DefaultStorageBackend, ProvisionFuture, StorageBackend};
pub use builder::TenetBuilder;
pub use encryption::EncryptionKey;
pub use error::*;
pub use mfa::{Authentication, PasskeyInfo, TotpEnrollment};
pub use page::Page;
pub use role::*;
/// The TLS library used, for [`TenetBuilder::tls_config`].
pub use rustls;
pub use storage::*;
pub use tenant::*;
pub use user::*;
pub use validation::{MAX_PASSWORD_LENGTH, MIN_PASSWORD_LENGTH};
/// The WebAuthn library used, to build the relying party.
#[cfg(feature = "webauthn")]
pub use webauthn_rs;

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
/// # async fn example() {
/// use stec_tenet::Tenet;
///
/// // Initialize Tenet with a custom database connection
/// let tenet = Tenet::new("postgres://user:password@localhost/mydb".to_string()).await;
///
/// // Create a new tenant
/// let tenant = tenet.create_tenant("My Company".to_string()).await.unwrap();
/// # }
/// ```
#[derive(Clone)]
pub struct Tenet {
    pool: Pool,
    settings: postgresql::database::Settings,
    key: Option<EncryptionKey>,
    lockout: Option<LockoutPolicy>,
    backend: std::sync::Arc<dyn StorageBackend>,
    #[cfg(feature = "webauthn")]
    webauthn: Option<std::sync::Arc<webauthn_rs::Webauthn>>,
}

impl std::fmt::Debug for Tenet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tenet").finish_non_exhaustive()
    }
}

impl Tenet {
    /// Runs pending migrations, for a `Tenet` built with
    /// [`TenetBuilder::run_migrations`] switched off. Also encrypts plaintext
    /// connection strings if a key is configured.
    ///
    /// # Errors
    ///
    /// Returns a `TenetError` if a migration fails.
    pub async fn migrate(&self) -> Result<(), TenetError> {
        let connection = postgresql::database::connect(&self.settings).await?;
        postgresql::database::migrate(connection).await?;
        if let Some(key) = &self.key {
            DbStorage::encrypt_plaintext(&self.pool, key).await?;
        }
        Ok(())
    }

    /// Creates a `Tenet` for the given database and runs pending migrations.
    ///
    /// Shorthand for [`Tenet::builder`] with the default options. Needs a Tokio
    /// runtime, like all of this library.
    ///
    /// # Panics
    ///
    /// Panics if the database is unreachable or the migrations fail. Use
    /// [`Tenet::try_new`] to handle these errors instead.
    ///
    /// ```no_run
    /// # async fn example() {
    /// use stec_tenet::Tenet;
    ///
    /// let tenet = Tenet::new("postgres://user:password@localhost/mydb".to_string()).await;
    /// # }
    /// ```
    pub async fn new(connection_string: String) -> Self {
        Self::try_new(connection_string)
            .await
            .expect("Unable to initialize Tenet")
    }

    /// Fallible variant of [`Tenet::new`].
    ///
    /// # Errors
    ///
    /// Returns a [`TenetError`] if the database is unreachable or the migrations
    /// fail.
    pub async fn try_new(connection_string: String) -> Result<Self, TenetError> {
        Self::builder(connection_string).connect().await
    }

    /// Like [`Tenet::try_new`], with the key that protects storage connection
    /// strings, see [`TenetBuilder::encryption_key`].
    ///
    /// # Errors
    ///
    /// Like [`Tenet::try_new`].
    pub async fn try_new_with_key(
        connection_string: String,
        key: EncryptionKey,
    ) -> Result<Self, TenetError> {
        Self::builder(connection_string)
            .encryption_key(key)
            .connect()
            .await
    }

    /// Configures a `Tenet`. An empty connection string stands for
    /// [`DEFAULT_DATABASE_URL`].
    pub fn builder(connection_string: impl Into<String>) -> TenetBuilder {
        TenetBuilder::new(connection_string.into())
    }

    fn handle(&self, tenant: &DbTenant) -> Tenant {
        let handle = Tenant::from_db(tenant, self.pool.clone(), self.key.clone(), self.lockout);
        let handle = Tenant {
            backend: Some(self.backend.clone()),
            ..handle
        };
        #[cfg(feature = "webauthn")]
        let handle = Tenant {
            webauthn: self.webauthn.clone(),
            ..handle
        };
        handle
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
    /// # async fn example() {
    /// use stec_tenet::Tenet;
    ///
    /// let tenet = Tenet::new("postgres://user:password@localhost/mydb".to_string()).await;
    /// let tenant_ids = tenet.get_tenant_ids().await;
    /// # }
    /// ```
    pub async fn get_tenant_ids(&self) -> Result<Vec<Uuid>, TenetError> {
        self.tenant_ids(None).await
    }

    /// Like [`Tenet::get_tenant_ids`], but only the given page.
    pub async fn get_tenant_ids_page(&self, page: Page) -> Result<Vec<Uuid>, TenetError> {
        self.tenant_ids(Some(page)).await
    }

    async fn tenant_ids(&self, page: Option<Page>) -> Result<Vec<Uuid>, TenetError> {
        let tenants = DbTenant::find_all(&self.pool, page).await?;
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
    pub async fn get_tenants_by_email(&self, email: String) -> Result<Vec<Tenant>, TenetError> {
        let mut tenants = Vec::new();
        for user in DbUser::find_all_by_email(&self.pool, email).await? {
            tenants.push(self.get_tenant_by_id(user.db_tenant_id).await?);
        }
        Ok(tenants)
    }

    /// The tenants with exactly this title. Titles are not unique.
    ///
    /// # Errors
    ///
    /// Returns a `TenetError` if the database cannot be queried.
    pub async fn get_tenants_by_title(&self, title: &str) -> Result<Vec<Tenant>, TenetError> {
        let tenants = DbTenant::find_by_title(&self.pool, title).await?;
        Ok(tenants.iter().map(|t| self.handle(t)).collect())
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
    pub async fn get_tenant_by_id(&self, tenant_id: uuid::Uuid) -> Result<Tenant, TenetError> {
        let db_tenant = DbTenant::find(&self.pool, tenant_id).await?;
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
    pub async fn set_tenant_title(
        &self,
        tenant_id: uuid::Uuid,
        title: String,
    ) -> Result<Tenant, TenetError> {
        let title = validation::not_blank("title", &title)?;
        let tenant_message = DbTenantMessage { title };

        let updated_tenant = DbTenant::update(&self.pool, tenant_id, tenant_message).await?;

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
    /// # async fn example() {
    /// use stec_tenet::Tenet;
    ///
    /// let tenet = Tenet::new("postgres://user:password@localhost/mydb".to_string()).await;
    /// let tenant = tenet.create_tenant("My Company".to_string()).await.unwrap();
    /// # }
    /// ```
    pub async fn create_tenant(&self, title: String) -> Result<Tenant, TenetError> {
        let title = validation::not_blank("title", &title)?;
        let tenant_message = DbTenantMessage { title };
        let created_tenant = DbTenant::create(&self.pool, tenant_message).await?;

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
    pub async fn delete_tenant(&self, tenant_id: uuid::Uuid) -> Result<(), TenetError> {
        DbTenant::delete(&self.pool, tenant_id).await
    }
}

#[cfg(test)]
mod security_tests;

/// Compiles the examples of the README.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

#[cfg(test)]
mod account_tests;

#[cfg(test)]
mod api_tests;

#[cfg(test)]
mod backend_tests;

#[cfg(test)]
mod builder_tests;

#[cfg(test)]
mod mfa_tests;

#[cfg(all(test, feature = "webauthn"))]
mod passkey_tests;

#[cfg(test)]
mod isolation_tests;

#[cfg(test)]
mod time_tests;

#[cfg(test)]
mod update_tests;

#[cfg(test)]
mod migration_tests;

#[cfg(test)]
mod tests {
    use crate::{application_type::ApplicationType, role_type::RoleType, user::NewUser};
    use testcontainers_modules::postgres::Postgres;
    use testcontainers_modules::testcontainers::{ContainerAsync, ImageExt, runners::AsyncRunner};

    use super::*;
    use diesel_async::{AsyncConnection, AsyncPgConnection, SimpleAsyncConnection};

    /// PostgreSQL version of the containers the tests start.
    const POSTGRES_TAG: &str = "16-alpine";

    async fn start_postgres() -> (ContainerAsync<Postgres>, String) {
        let node = Postgres::default()
            .with_tag(POSTGRES_TAG)
            .start()
            .await
            .expect("Unable to start container");
        let host = node.get_host().await.unwrap();
        let port = node.get_host_port_ipv4(5432).await.unwrap();
        let url = format!("postgres://postgres:postgres@{host}:{port}/postgres");
        (node, url)
    }

    /// A plain connection, to look behind the library's back.
    pub(crate) async fn connect(url: &str) -> AsyncPgConnection {
        AsyncPgConnection::establish(url).await.unwrap()
    }

    /// Runs `test_code` against an empty database of its own.
    ///
    /// If `TENET_TEST_DATABASE_URL` names a server (URL without a database), the
    /// database is created there; otherwise a container is started for it.
    pub(crate) async fn test_harness(test_code: impl AsyncFnOnce(String)) {
        let Ok(server) = std::env::var("TENET_TEST_DATABASE_URL") else {
            let (node, url) = start_postgres().await;
            test_code(url).await;
            node.stop()
                .await
                .expect("Failed to stop postgres container");
            return;
        };

        let server = server.trim_end_matches('/');
        let mut admin = connect(&format!("{server}/postgres")).await;
        let database = format!("tenet_test_{}", Uuid::new_v4().simple());
        admin
            .batch_execute(&format!("CREATE DATABASE {database}"))
            .await
            .unwrap();
        test_code(format!("{server}/{database}")).await;
        // A failed test leaves its database behind for inspection.
        admin
            .batch_execute(&format!("DROP DATABASE {database} WITH (FORCE)"))
            .await
            .unwrap();
    }

    /// Regression test for https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/7
    ///
    /// Previously, `Tenet::new().await` stored its connection string and connection pool in
    /// process-wide `OnceLock` statics, so only the *first* `Tenet::new().await` call in a
    /// process actually took effect. A second `Tenet::new().await` call with a different
    /// connection string would silently keep using the first instance's pool, and
    /// stopping the first container (as this test does, mid-test) would break all
    /// later usage in the process - even of `Tenet` instances built from a perfectly
    /// valid, still-running connection string.
    #[tokio::test]
    async fn multiple_tenet_instances_use_independent_pools_test() {
        let (node_a, connection_string_a) = start_postgres().await;
        let (node_b, connection_string_b) = start_postgres().await;

        // Create the first Tenet instance and a tenant in its database.
        let tenet_a = Tenet::new(connection_string_a).await;
        let tenant_a = tenet_a.create_tenant("Tenant A".to_string()).await.unwrap();

        // Creating a second Tenet instance against a *different* database must not
        // silently reuse the first instance's connection string/pool.
        let tenet_b = Tenet::new(connection_string_b).await;
        let tenant_b = tenet_b.create_tenant("Tenant B".to_string()).await.unwrap();

        // Each instance only sees the tenant created through itself.
        assert!(tenet_a.get_tenant_by_id(tenant_a.id).await.is_ok());
        assert!(matches!(
            tenet_a.get_tenant_by_id(tenant_b.id).await,
            Err(TenetError::NotFoundError)
        ));
        assert!(tenet_b.get_tenant_by_id(tenant_b.id).await.is_ok());
        assert!(matches!(
            tenet_b.get_tenant_by_id(tenant_a.id).await,
            Err(TenetError::NotFoundError)
        ));

        // Stopping the first container must not affect the second, still-running,
        // Tenet instance - this used to fail because both shared a single global pool.
        node_a
            .stop()
            .await
            .expect("Failed to stop postgres container A");

        let reloaded_tenant_b = tenet_b.get_tenant_by_id(tenant_b.id).await.unwrap();
        assert_eq!(tenant_b.title, reloaded_tenant_b.title);

        node_b
            .stop()
            .await
            .expect("Failed to stop postgres container B");
    }

    /// Regression test for https://github.com/stec-ug-haftungsbeschrankt/tenet/issues/11
    ///
    /// Many `Tenet` instances created at once against the same fresh database
    /// used to race in `run_pending_migrations` and panic.
    #[tokio::test]
    async fn concurrent_tenet_new_on_fresh_database_test() {
        test_harness(async |connection_string| {
            let mut tasks = tokio::task::JoinSet::new();
            for _ in 0..8 {
                let url = connection_string.clone();
                tasks.spawn(async move { Tenet::try_new(url).await.map(|_| ()) });
            }

            while let Some(result) = tasks.join_next().await {
                result
                    .expect("task panicked")
                    .expect("Tenet::try_new failed");
            }
        })
        .await;
    }

    #[tokio::test]
    async fn try_new_returns_error_for_unreachable_database_test() {
        let result = Tenet::try_new(
            "postgres://postgres:secret@127.0.0.1:1/postgres?connect_timeout=1".to_string(),
        )
        .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn create_tenant_test() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string).await;

            let title: String = "SomeTenantTitle".to_string();
            let tenant = tenet.create_tenant(title.clone()).await.unwrap();
            assert_eq!(title, tenant.title);

            let loaded_tenant = tenet.get_tenant_by_id(tenant.id).await.unwrap();
            assert_eq!(title, loaded_tenant.title);
        })
        .await;
    }

    #[tokio::test]
    async fn get_tenant_ids_test() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string).await;

            let precondition = tenet.get_tenant_ids().await.unwrap();
            assert_eq!(0, precondition.len(), "Table must be empty");

            let title: String = "SomeTenantTitle".to_string();
            let tenant_a = tenet.create_tenant(title.clone()).await.unwrap();
            let tenant_b = tenet.create_tenant(title.clone()).await.unwrap();

            let tenants = tenet.get_tenant_ids().await.unwrap();

            assert_eq!(2, tenants.len());
            assert!(tenants.iter().any(|t| t == &tenant_a.id));
            assert!(tenants.iter().any(|t| t == &tenant_b.id));
        })
        .await;
    }

    #[tokio::test]
    async fn create_user() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string).await;

            let tenant = tenet
                .create_tenant("TenantTitle".to_string())
                .await
                .unwrap();

            let user = NewUser {
                email_verified: true,
                ..NewUser::new(
                    "someone@something.de".to_string(),
                    "Danny Crane".to_string(),
                    "password".to_string(),
                )
            };

            let created_user = tenant.add_user(&user).await.unwrap();

            assert_eq!(user.full_name, created_user.full_name);
            assert_eq!(
                user.password_hash_algorithm,
                created_user.password_hash_algorithm
            );
            assert_eq!(user.email, created_user.email);
            assert_eq!(user.email_verified, created_user.email_verified);
            assert_eq!(tenant.id, created_user.db_tenant_id);

            let get_user = tenant.get_user_by_id(created_user.id).await.unwrap();

            assert_eq!(created_user.id, get_user.id);
        })
        .await;
    }

    #[tokio::test]
    async fn create_application() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string).await;

            let tenant = tenet
                .create_tenant("TenantTitle".to_string())
                .await
                .unwrap();

            let storage = Storage::new_json_file("some_path", tenant.id);
            let storage = tenant.add_storage(&storage).await.unwrap();

            let application = Application::new(ApplicationType::Shop, storage.id, tenant.id);
            let created_application = tenant.add_application(&application).await.unwrap();

            assert_eq!(
                application.application_type,
                created_application.application_type
            );
            assert_eq!(application.storage_id, created_application.storage_id);
            assert_eq!(application.db_tenant_id, created_application.db_tenant_id);

            let get_application = tenant
                .get_application_by_id(created_application.id)
                .await
                .unwrap();

            assert_eq!(created_application.id, get_application.id);
        })
        .await;
    }

    #[tokio::test]
    async fn create_role() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string).await;
            let tenant = tenet
                .create_tenant("TenantTitle".to_string())
                .await
                .unwrap();

            let storage = Storage::new_json_file("some_path", tenant.id);
            let storage = tenant.add_storage(&storage).await.unwrap();

            let application = Application::new(ApplicationType::Shop, storage.id, tenant.id);
            let created_application = tenant.add_application(&application).await.unwrap();

            let user = NewUser {
                email_verified: true,
                ..NewUser::new(
                    "someone@something.de".to_string(),
                    "Danny Crane".to_string(),
                    "password".to_string(),
                )
            };
            let created_user = tenant.add_user(&user).await.unwrap();

            let role = Role::new(
                RoleType::Administrator,
                created_user.id,
                created_application.id,
                tenant.id,
            );
            let created_role = tenant.add_role(&role).await.unwrap();

            assert_eq!(role.role_type, created_role.role_type);
            assert_eq!(role.user_id, created_role.user_id);
            assert_eq!(role.application_id, created_role.application_id);
            assert_eq!(role.db_tenant_id, created_role.db_tenant_id);

            let get_role = tenant.get_role_by_id(created_role.id).await.unwrap();

            assert_eq!(created_role.id, get_role.id);
        })
        .await;
    }

    #[tokio::test]
    async fn update_tenant_title() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string).await;

            // Create a tenant with initial title
            let initial_title = "Initial Title".to_string();
            let tenant = tenet.create_tenant(initial_title.clone()).await.unwrap();
            assert_eq!(initial_title, tenant.title);

            // Update the tenant title
            let new_title = "Updated Title".to_string();
            let updated_tenant = tenet
                .set_tenant_title(tenant.id, new_title.clone())
                .await
                .unwrap();

            // Verify title was updated
            assert_eq!(new_title, updated_tenant.title);

            // Fetch tenant and verify title persisted
            let fetched_tenant = tenet.get_tenant_by_id(tenant.id).await.unwrap();
            assert_eq!(new_title, fetched_tenant.title);
        })
        .await;
    }

    #[tokio::test]
    async fn delete_tenant_test() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string).await;

            // Create a tenant
            let tenant = tenet
                .create_tenant("Tenant to Delete".to_string())
                .await
                .unwrap();

            // Verify tenant was created
            let tenant_ids_before = tenet.get_tenant_ids().await.unwrap();
            assert!(tenant_ids_before.contains(&tenant.id));

            // Delete the tenant
            let delete_result = tenet.delete_tenant(tenant.id).await;
            assert!(delete_result.is_ok());

            // Verify tenant was deleted
            let tenant_ids_after = tenet.get_tenant_ids().await.unwrap();
            assert!(!tenant_ids_after.contains(&tenant.id));

            // Try to get the deleted tenant
            let deleted_tenant = tenet.get_tenant_by_id(tenant.id).await;
            assert!(matches!(deleted_tenant, Err(TenetError::NotFoundError)));
        })
        .await;
    }

    #[tokio::test]
    async fn same_email_in_several_tenants_test() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string).await;
            let a = tenet.create_tenant("a".to_string()).await.unwrap();
            let b = tenet.create_tenant("b".to_string()).await.unwrap();
            let email = "x@example.com".to_string();
            assert!(
                tenet
                    .get_tenants_by_email(email.clone())
                    .await
                    .unwrap()
                    .is_empty()
            );

            a.add_user(&NewUser::new(&email, "X", "password-a"))
                .await
                .unwrap();
            b.add_user(&NewUser::new(&email, "X", "password-b"))
                .await
                .unwrap();

            let ids: Vec<_> = tenet
                .get_tenants_by_email("X@example.com".to_string())
                .await
                .unwrap()
                .iter()
                .map(|tenant| tenant.id)
                .collect();
            assert_eq!(2, ids.len());
            assert!(ids.contains(&a.id) && ids.contains(&b.id));

            let login = async |tenant: &Tenant, password: &str| {
                tenant
                    .authenticate_user(email.clone(), password.to_string())
                    .await
                    .unwrap()
                    .into_user()
                    .is_some()
            };
            assert!(login(&a, "password-a").await && login(&b, "password-b").await);
            assert!(!login(&a, "password-b").await && !login(&b, "password-a").await);
        })
        .await;
    }

    #[tokio::test]
    async fn role_checks_test() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string).await;
            let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
            let storage = tenant
                .add_storage(&Storage::new_json_file("p", tenant.id))
                .await
                .unwrap();
            let shop = Application::new(ApplicationType::Shop, storage.id, tenant.id);
            let first = tenant.add_application(&shop).await.unwrap();
            let second = tenant.add_application(&shop).await.unwrap();
            let user = tenant
                .add_user(&NewUser::new("x@example.com", "X", "password"))
                .await
                .unwrap();
            tenant
                .add_role(&Role::new(RoleType::User, user.id, first.id, tenant.id))
                .await
                .unwrap();

            let has = async |app, role| tenant.has_role(user.id, app, role).await.unwrap();
            assert!(has(first.id, RoleType::User).await);
            assert!(!has(first.id, RoleType::Administrator).await);
            assert!(!has(second.id, RoleType::User).await);
            assert_eq!(
                1,
                tenant
                    .get_roles_for_application(first.id)
                    .await
                    .unwrap()
                    .len()
            );
            assert!(
                tenant
                    .get_roles_for_application(second.id)
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Another tenant sees none of it.
            let other = tenet.create_tenant("b".to_string()).await.unwrap();
            assert!(
                !other
                    .has_role(user.id, first.id, RoleType::User)
                    .await
                    .unwrap()
            );
            assert!(
                other
                    .get_roles_for_application(first.id)
                    .await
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
                .await
                .unwrap();
            assert!(has(admin.application_id, RoleType::User).await);
        })
        .await;
    }

    #[tokio::test]
    async fn user_password_verification_test() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string).await;
            let tenant = tenet
                .create_tenant("Password Test Tenant".to_string())
                .await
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
            let created_user = tenant.add_user(&user).await.unwrap();

            // Verify correct password works
            let authenticated = tenant
                .authenticate_user(user.email.clone(), password.clone())
                .await
                .unwrap()
                .into_user()
                .unwrap();
            assert_eq!(created_user.id, authenticated.id);

            // Verify incorrect password fails
            assert!(
                tenant
                    .authenticate_user(user.email.clone(), "wrong_password".to_string())
                    .await
                    .unwrap()
                    .into_user()
                    .is_none()
            );
        })
        .await;
    }

    #[tokio::test]
    async fn get_roles_for_user_test() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string).await;
            let tenant = tenet
                .create_tenant("Role Test Tenant".to_string())
                .await
                .unwrap();

            // Create storage and application
            let storage = Storage::new_json_file("role_test_path", tenant.id);
            let storage = tenant.add_storage(&storage).await.unwrap();

            let application = Application::new(ApplicationType::Shop, storage.id, tenant.id);
            let application = tenant.add_application(&application).await.unwrap();

            // Create a user
            let user = NewUser {
                email_verified: true,
                ..NewUser::new(
                    "role.test@example.com".to_string(),
                    "Role Tester".to_string(),
                    "password".to_string(),
                )
            };
            let user = tenant.add_user(&user).await.unwrap();

            // Initially user should have no roles
            let initial_roles = tenant.get_roles_for_user(user.id).await.unwrap();
            assert_eq!(0, initial_roles.len());

            // Assign user an Administrator role
            let admin_role = Role::new(RoleType::Administrator, user.id, application.id, tenant.id);
            let _admin_role = tenant.add_role(&admin_role).await.unwrap();

            // User should now have one role
            let roles_after_admin = tenant.get_roles_for_user(user.id).await.unwrap();
            assert_eq!(1, roles_after_admin.len());
            assert_eq!(RoleType::Administrator, roles_after_admin[0].role_type);

            // A second role for the same application is rejected
            let user_role = Role::new(RoleType::User, user.id, application.id, tenant.id);
            assert!(matches!(
                tenant.add_role(&user_role).await,
                Err(TenetError::AlreadyExists(_))
            ));
            assert!(matches!(
                tenant.add_role(&admin_role).await,
                Err(TenetError::AlreadyExists(_))
            ));
            assert_eq!(1, tenant.get_roles_for_user(user.id).await.unwrap().len());
        })
        .await;
    }

    #[tokio::test]
    async fn database_errors_are_not_reported_as_empty_results_test() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string.clone()).await;
            let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
            let mut connection = connect(&connection_string).await;
            connection
                .batch_execute("DROP TABLE roles, applications, storages, users, tenants CASCADE")
                .await
                .unwrap();

            fn failed<T>(result: Result<T, TenetError>) -> bool {
                matches!(result, Err(TenetError::DatabaseError(_)))
            }
            assert!(failed(tenet.get_tenant_ids().await));
            assert!(failed(tenet.get_tenant_by_id(tenant.id).await));
            assert!(failed(tenant.get_users().await));
            assert!(failed(tenant.get_user_ids().await));
            assert!(failed(tenant.get_applications().await));
            assert!(failed(tenant.get_storages().await));
            assert!(failed(tenant.get_roles().await));
            assert!(failed(
                tenant.contains_username("a@example.com".to_string()).await
            ));
        })
        .await;
    }

    #[tokio::test]
    async fn duplicate_email_returns_already_exists_test() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string).await;
            let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
            let user = NewUser::new("a@example.com", "A", "password");

            assert!(!tenant.contains_username(user.email.clone()).await.unwrap());
            tenant.add_user(&user).await.unwrap();
            assert!(tenant.contains_username(user.email.clone()).await.unwrap());
            assert!(matches!(
                tenant.add_user(&user).await,
                Err(TenetError::AlreadyExists(_))
            ));
        })
        .await;
    }

    #[tokio::test]
    async fn unknown_enum_values_return_invalid_data_test() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string.clone()).await;
            let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
            let storage = tenant
                .add_storage(&Storage::new_json_file("p", tenant.id))
                .await
                .unwrap();
            let application = tenant
                .add_application(&Application::new(
                    ApplicationType::Shop,
                    storage.id,
                    tenant.id,
                ))
                .await
                .unwrap();
            let user = tenant
                .add_user(&NewUser::new("a@example.com", "A", "password"))
                .await
                .unwrap();
            tenant
                .add_role(&Role::new(
                    RoleType::User,
                    user.id,
                    application.id,
                    tenant.id,
                ))
                .await
                .unwrap();

            connect(&connection_string)
                .await
                .batch_execute(
                    "UPDATE users SET encryption_mode = 'x';
                     UPDATE roles SET role_type = 'x';
                     UPDATE applications SET application_type = 'x';
                     UPDATE storages SET storage_type = 'x';",
                )
                .await
                .unwrap();

            fn invalid<T>(result: Result<T, TenetError>) -> bool {
                matches!(result, Err(TenetError::InvalidData(_)))
            }
            assert!(invalid(tenant.get_users().await));
            assert!(invalid(tenant.get_user_by_id(user.id).await));
            assert!(invalid(tenant.get_roles().await));
            assert!(invalid(tenant.get_applications().await));
            assert!(invalid(tenant.get_storages().await));
        })
        .await;
    }

    #[tokio::test]
    async fn delete_populated_records_test() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string).await;
            let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
            let storage = tenant
                .add_storage(&Storage::new_json_file("p", tenant.id))
                .await
                .unwrap();
            let shop = Application::new(ApplicationType::Shop, storage.id, tenant.id);
            let first = tenant.add_application(&shop).await.unwrap();
            let second = tenant.add_application(&shop).await.unwrap();
            let user = tenant
                .add_user(&NewUser::new("a@example.com", "A", "password"))
                .await
                .unwrap();
            let other = tenant
                .add_user(&NewUser::new("b@example.com", "B", "password"))
                .await
                .unwrap();
            for (user_id, application_id) in [
                (user.id, first.id),
                (other.id, second.id),
                (other.id, first.id),
            ] {
                let role = Role::new(RoleType::User, user_id, application_id, tenant.id);
                tenant.add_role(&role).await.unwrap();
            }

            assert!(matches!(
                tenant.delete_storage(storage.id).await,
                Err(TenetError::InUse)
            ));

            tenant.delete_user(user.id).await.unwrap();
            assert_eq!(2, tenant.get_roles().await.unwrap().len());
            tenant.delete_application(second.id).await.unwrap();
            assert_eq!(1, tenant.get_roles().await.unwrap().len());

            tenet.delete_tenant(tenant.id).await.unwrap();
            assert!(tenant.get_users().await.unwrap().is_empty());
            assert!(tenant.get_applications().await.unwrap().is_empty());
            assert!(tenant.get_storages().await.unwrap().is_empty());
            assert!(tenant.get_roles().await.unwrap().is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn updated_at_is_set_on_update_test() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string.clone()).await;
            let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
            assert!(tenant.updated_at.is_none());
            let storage = tenant
                .add_storage(&Storage::new_json_file("p", tenant.id))
                .await
                .unwrap();
            let application = tenant
                .add_application(&Application::new(
                    ApplicationType::Shop,
                    storage.id,
                    tenant.id,
                ))
                .await
                .unwrap();
            let user = tenant
                .add_user(&NewUser::new("a@example.com", "A", "password"))
                .await
                .unwrap();
            let role = tenant
                .add_role(&Role::new(
                    RoleType::User,
                    user.id,
                    application.id,
                    tenant.id,
                ))
                .await
                .unwrap();

            // A database time zone other than UTC must not shift the value.
            connect(&connection_string)
                .await
                .batch_execute(
                    "SET TIME ZONE 'Asia/Tokyo';
                     UPDATE tenants SET title = 'b';
                     UPDATE users SET full_name = 'b';
                     UPDATE storages SET path = 'b';
                     UPDATE applications SET storage_id = NULL;
                     UPDATE roles SET role_type = 'Administrator';",
                )
                .await
                .unwrap();

            let now = crate::time::utc_now();
            for updated_at in [
                tenet.get_tenant_by_id(tenant.id).await.unwrap().updated_at,
                tenant.get_user_by_id(user.id).await.unwrap().updated_at,
                tenant
                    .get_storage_by_id(storage.id)
                    .await
                    .unwrap()
                    .updated_at,
                tenant
                    .get_application_by_id(application.id)
                    .await
                    .unwrap()
                    .updated_at,
                tenant.get_role_by_id(role.id).await.unwrap().updated_at,
            ] {
                let age = now.duration_since(updated_at.expect("updated_at not set"));
                assert!(age.as_mins().abs() < 5, "{age:?}");
            }
        })
        .await;
    }

    #[tokio::test]
    async fn detached_tenant_never_connects_test() {
        let new = Tenant::new("a".to_string());
        let deserialized: Tenant =
            serde_json::from_str(&serde_json::to_string(&new).unwrap()).unwrap();

        for tenant in [new, deserialized] {
            fn detached<T>(result: Result<T, TenetError>) -> bool {
                matches!(result, Err(TenetError::NotConnected))
            }
            let id = tenant.id;
            assert!(detached(tenant.get_users().await));
            assert!(detached(tenant.get_applications().await));
            assert!(detached(tenant.get_storages().await));
            assert!(detached(tenant.get_roles().await));
            assert!(detached(tenant.delete_user(id).await));
            assert!(detached(
                tenant
                    .add_user(&NewUser::new("a@example.com", "A", "password"))
                    .await
            ));
        }
    }

    #[tokio::test]
    async fn input_is_validated_and_email_case_ignored_test() {
        test_harness(async |connection_string| {
            let tenet = Tenet::new(connection_string).await;
            fn rejected<T>(result: Result<T, TenetError>) -> bool {
                matches!(result, Err(TenetError::Validation(_)))
            }
            assert!(rejected(tenet.create_tenant(" ".to_string()).await));
            let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
            assert!(rejected(
                tenet.set_tenant_title(tenant.id, String::new()).await
            ));

            for (email, name, password) in [
                ("", "A", "password"),
                ("a@x.de", " ", "password"),
                ("a@x.de", "A", ""),
            ] {
                assert!(rejected(
                    tenant.add_user(&NewUser::new(email, name, password)).await
                ));
            }

            let user = tenant
                .add_user(&NewUser::new(" A@X.de ", "A", "password"))
                .await
                .unwrap();
            assert_eq!("a@x.de", user.email);
            assert!(matches!(
                tenant
                    .add_user(&NewUser::new("a@x.DE", "B", "password"))
                    .await,
                Err(TenetError::AlreadyExists(_))
            ));
            assert!(
                tenant
                    .contains_username("A@x.de".to_string())
                    .await
                    .unwrap()
            );
            let login = tenant
                .authenticate_user("A@X.DE".to_string(), "password".to_string())
                .await;
            assert!(login.unwrap().into_user().is_some());
        })
        .await;
    }
}
