use std::{path::PathBuf, sync::Arc, time::Duration};

use log::info;

use crate::{
    DEFAULT_DATABASE_URL, DefaultStorageBackend, EncryptionKey, LockoutPolicy, StorageBackend,
    Tenet, TenetError,
    postgresql::{database, dbstorage::DbStorage},
};

/// Options for connecting a [`Tenet`], created with [`Tenet::builder`].
///
/// ```no_run
/// # async fn example() -> Result<(), stec_tenet::TenetError> {
/// use std::time::Duration;
/// use stec_tenet::Tenet;
///
/// let tenet = Tenet::builder("postgres://user:password@localhost/mydb")
///     .max_connections(20)
///     .connection_timeout(Duration::from_secs(5))
///     .run_migrations(false)
///     .connect()
///     .await?;
/// # Ok(())
/// # }
/// ```
#[must_use]
pub struct TenetBuilder {
    url: String,
    key: Option<EncryptionKey>,
    lockout: Option<LockoutPolicy>,
    storage_root: Option<PathBuf>,
    backend: Option<Arc<dyn StorageBackend>>,
    #[cfg(feature = "webauthn")]
    webauthn: Option<Arc<webauthn_rs::Webauthn>>,
    max_connections: u32,
    connection_timeout: Duration,
    run_migrations: bool,
    tls: Option<Arc<rustls::ClientConfig>>,
}

impl TenetBuilder {
    pub(crate) fn new(url: String) -> Self {
        TenetBuilder {
            url,
            key: None,
            lockout: Some(LockoutPolicy::default()),
            storage_root: None,
            backend: None,
            #[cfg(feature = "webauthn")]
            webauthn: None,
            max_connections: 10,
            connection_timeout: Duration::from_secs(30),
            run_migrations: true,
            tls: None,
        }
    }

    /// The key that protects storage connection strings; required to store or
    /// read them. Strings an earlier version stored in plain text are encrypted
    /// on connect.
    pub fn encryption_key(mut self, key: EncryptionKey) -> Self {
        self.key = Some(key);
        self
    }

    /// When accounts are locked after failed logins; `None` never locks them.
    /// The default is [`LockoutPolicy::default`].
    pub fn lockout(mut self, policy: Option<LockoutPolicy>) -> Self {
        self.lockout = policy;
        self
    }

    /// The WebAuthn relying party (your domain), needed for passkeys.
    ///
    /// ```no_run
    /// use std::sync::Arc;
    /// use stec_tenet::{Tenet, webauthn_rs::{WebauthnBuilder, prelude::Url}};
    ///
    /// let origin = Url::parse("https://example.com").unwrap();
    /// let webauthn = WebauthnBuilder::new("example.com", &origin).unwrap().build().unwrap();
    /// let builder = Tenet::builder("postgres://localhost/tenet").webauthn(Arc::new(webauthn));
    /// ```
    #[cfg(feature = "webauthn")]
    pub fn webauthn(mut self, webauthn: Arc<webauthn_rs::Webauthn>) -> Self {
        self.webauthn = Some(webauthn);
        self
    }

    /// The directory below which file storages are provisioned. It must exist.
    pub fn storage_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.storage_root = Some(root.into());
        self
    }

    /// Replaces the [`DefaultStorageBackend`]; `storage_root` is then unused.
    pub fn storage_backend(mut self, backend: Arc<dyn StorageBackend>) -> Self {
        self.backend = Some(backend);
        self
    }

    /// The size of the connection pool, 10 by default. 0 is treated as 1.
    pub fn max_connections(mut self, max_connections: u32) -> Self {
        self.max_connections = max_connections.max(1);
        self
    }

    /// How long a call waits for a connection, 30 seconds by default.
    pub fn connection_timeout(mut self, timeout: Duration) -> Self {
        self.connection_timeout = timeout.max(Duration::from_millis(1));
        self
    }

    /// Whether [`TenetBuilder::connect`] runs pending migrations (default).
    /// Switch it off to run them separately with [`Tenet::migrate`].
    pub fn run_migrations(mut self, run: bool) -> Self {
        self.run_migrations = run;
        self
    }

    /// Replaces the TLS configuration, for example to trust a private
    /// certificate authority. By default the certificate is verified against
    /// the certificates the operating system trusts. Whether TLS is used is
    /// decided by `sslmode` in the connection string.
    pub fn tls_config(mut self, config: rustls::ClientConfig) -> Self {
        self.tls = Some(Arc::new(config));
        self
    }

    /// Connects to the database.
    ///
    /// # Errors
    ///
    /// Returns a [`TenetError`] if the database is unreachable or the migrations
    /// fail.
    pub async fn connect(self) -> Result<Tenet, TenetError> {
        let url = if self.url.is_empty() {
            info!("Database url not set, using default ConnectionString");
            DEFAULT_DATABASE_URL.to_string()
        } else {
            self.url
        };
        info!("Initializing Tenet Database");
        info!(
            "Tenet connection string: {}",
            database::redact_connection_string(&url)
        );
        let backend = self.backend.unwrap_or_else(|| {
            Arc::new(DefaultStorageBackend::new(
                self.storage_root,
                self.tls.clone(),
            ))
        });
        let settings = database::Settings { url, tls: self.tls };

        // Also establishes that the database can be reached at all: the pool
        // would only report a timeout.
        let connection = database::connect(&settings).await?;
        if self.run_migrations {
            database::migrate(connection).await?;
        }

        let pool = database::build_pool(
            settings.clone(),
            self.max_connections,
            self.connection_timeout,
        )
        .await?;
        if self.run_migrations
            && let Some(key) = &self.key
        {
            DbStorage::encrypt_plaintext(&pool, key).await?;
        }

        Ok(Tenet {
            pool,
            settings,
            key: self.key,
            lockout: self.lockout,
            backend,
            #[cfg(feature = "webauthn")]
            webauthn: self.webauthn,
        })
    }
}
