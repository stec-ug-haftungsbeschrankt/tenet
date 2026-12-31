use std::{sync::Arc, time::Duration};

use diesel::{ConnectionError, ConnectionResult, pg::Pg};
use diesel_async::{
    AsyncPgConnection,
    async_connection_wrapper::AsyncConnectionWrapper,
    pooled_connection::{AsyncDieselConnectionManager, ManagerConfig},
};
use diesel_migrations::{EmbeddedMigrations, MigrationHarness, embed_migrations};
use log::info;
use rustls_platform_verifier::BuilderVerifierExt;
use tokio_postgres_rustls::MakeRustlsConnect;

use crate::error::TenetError;

/// Connection pool type backing a [`crate::Tenet`] instance.
///
/// Each `Tenet` owns its own `Pool`, built from the connection string it was
/// constructed with. This is cheap to clone (it's an `Arc` internally), so
/// multiple `Tenet` instances pointing at different databases can coexist in
/// the same process without interfering with one another.
pub type Pool = bb8::Pool<AsyncDieselConnectionManager<AsyncPgConnection>>;
pub type DbConnection<'a> =
    bb8::PooledConnection<'a, AsyncDieselConnectionManager<AsyncPgConnection>>;

pub const MIGRATIONS: EmbeddedMigrations = embed_migrations!();

/// Key of the Postgres advisory lock that serialises migrations across
/// connections, processes and hosts ("TENETMIG" as ASCII bytes).
const MIGRATION_LOCK_KEY: i64 = 0x54454E45544D4947;

/// What is needed to open connections to one database.
#[derive(Clone)]
pub struct Settings {
    pub url: String,
    /// TLS configuration; `None` verifies against the system's certificates.
    pub tls: Option<Arc<rustls::ClientConfig>>,
}

fn system_tls() -> Result<rustls::ClientConfig, rustls::Error> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    Ok(rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_platform_verifier()?
        .with_no_client_auth())
}

/// The message of an error and of everything that caused it.
pub fn describe(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        message = format!("{message}: {cause}");
        source = cause.source();
    }
    message
}

/// Opens a bare connection with the library's TLS rules.
pub async fn open(
    config: &tokio_postgres::Config,
    tls: Option<&rustls::ClientConfig>,
) -> Result<tokio_postgres::Client, tokio_postgres::Error> {
    let tls = match tls {
        Some(config) => config.clone(),
        // Without any certificate store no server can be verified; TLS then
        // fails at the handshake.
        None => system_tls().unwrap_or_else(|_| {
            rustls::ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::aws_lc_rs::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .expect("the provider supports the default versions")
            .with_root_certificates(rustls::RootCertStore::empty())
            .with_no_client_auth()
        }),
    };
    let (client, connection) = config.connect(MakeRustlsConnect::new(tls)).await?;
    tokio::spawn(connection);
    Ok(client)
}

async fn establish(settings: Settings) -> ConnectionResult<AsyncPgConnection> {
    let bad = |error: &dyn std::error::Error| ConnectionError::BadConnection(describe(error));

    let tls = match settings.tls {
        Some(config) => (*config).clone(),
        None => system_tls().map_err(|e| bad(&e))?,
    };
    let (client, connection) = tokio_postgres::connect(&settings.url, MakeRustlsConnect::new(tls))
        .await
        .map_err(|e| bad(&e))?;
    AsyncPgConnection::try_from_client_and_connection(client, connection).await
}

/// Opens a single connection, outside of any pool.
pub async fn connect(settings: &Settings) -> Result<AsyncPgConnection, TenetError> {
    establish(settings.clone())
        .await
        .map_err(|e| TenetError::DatabaseConnectionError(e.to_string()))
}

/// Builds the pool. Connections are opened when they are first needed.
pub async fn build_pool(
    settings: Settings,
    max_connections: u32,
    connection_timeout: Duration,
) -> Result<Pool, TenetError> {
    let url = settings.url.clone();
    let mut config = ManagerConfig::<AsyncPgConnection>::default();
    config.custom_setup = Box::new(move |_url| Box::pin(establish(settings.clone())));
    let manager = AsyncDieselConnectionManager::new_with_config(url, config);

    Pool::builder()
        .max_size(max_connections)
        .connection_timeout(connection_timeout)
        .build(manager)
        .await
        .map_err(|e| TenetError::DatabaseConnectionError(describe(&e)))
}

/// Reduces a connection string to what can safely be logged: scheme, host and
/// database. The userinfo part is masked and the query, which may carry
/// `password` or `sslpassword`, is dropped. Anything else is redacted entirely.
pub fn redact_connection_string(connection_string: &str) -> String {
    let Some((scheme, rest)) = connection_string.split_once("://") else {
        return "<redacted>".to_string();
    };

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(authority_end);
    // An '@' further back can mean that the password contains an unencoded
    // '/', '?' or '#', so nothing can be told apart reliably.
    if tail.contains('@') {
        return format!("{scheme}://<redacted>");
    }

    let host = match authority.rsplit_once('@') {
        Some((_, host)) => format!("***@{host}"),
        None => authority.to_string(),
    };
    let path_end = tail.find(['?', '#']).unwrap_or(tail.len());
    let (path, query) = tail.split_at(path_end);
    let query = if query.is_empty() { "" } else { "?***" };

    format!("{scheme}://{host}{path}{query}")
}

/// Runs pending migrations while holding a session-level Postgres advisory
/// lock, so concurrent callers (threads, processes, pods) run them one after
/// another. Whoever gets the lock second finds the work already done.
fn run_migrations_locked<C>(connection: &mut C) -> Result<(), TenetError>
where
    C: diesel::connection::LoadConnection<Backend = Pg> + MigrationHarness<Pg>,
{
    use diesel::RunQueryDsl;

    diesel::sql_query("SELECT pg_advisory_lock($1)")
        .bind::<diesel::sql_types::BigInt, _>(MIGRATION_LOCK_KEY)
        .execute(connection)?;

    let result = connection
        .run_pending_migrations(MIGRATIONS)
        .map(|_| ())
        .map_err(|e| TenetError::MigrationError(e.to_string()));

    // The lock is also released when the connection closes, so a failed unlock
    // must not mask the migration result.
    let _ = diesel::sql_query("SELECT pg_advisory_unlock($1)")
        .bind::<diesel::sql_types::BigInt, _>(MIGRATION_LOCK_KEY)
        .execute(connection);

    result
}

/// Runs pending migrations over the given connection.
pub async fn migrate(connection: AsyncPgConnection) -> Result<(), TenetError> {
    info!("Running pending database migrations...");
    // diesel's migration harness is synchronous.
    let mut wrapper = AsyncConnectionWrapper::<AsyncPgConnection>::from(connection);
    blocking(move || run_migrations_locked(&mut wrapper)).await?;
    info!("Database migrations completed");
    Ok(())
}

/// Runs work that blocks or needs much CPU time away from the async runtime.
pub async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, TenetError> + Send + 'static,
) -> Result<T, TenetError> {
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => result,
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}

pub async fn connection(pool: &Pool) -> Result<DbConnection<'_>, TenetError> {
    pool.get()
        .await
        .map_err(|e| TenetError::DatabaseConnectionError(describe(&e)))
}

#[cfg(test)]
mod tests {
    use super::redact_connection_string;

    #[test]
    fn redacts_userinfo_and_query() {
        assert_eq!(
            "postgres://***@localhost:5432/db?***",
            redact_connection_string("postgres://user:secret@localhost:5432/db?sslmode=disable")
        );
    }

    #[test]
    fn redacts_password_query_parameters() {
        for query in [
            "user=x&password=SECRET",
            "sslpassword=SECRET",
            "pass%77ord=SECRET",
        ] {
            let redacted = redact_connection_string(&format!("postgres://h/db?{query}"));
            assert_eq!("postgres://h/db?***", redacted);
        }
    }

    #[test]
    fn redacts_password_containing_at_sign() {
        assert_eq!(
            "postgres://***@host/db",
            redact_connection_string("postgres://user:p@ss@host/db")
        );
    }

    #[test]
    fn redacts_completely_if_password_contains_delimiters() {
        for password in ["pa/ss", "pa?ss", "pa#ss"] {
            let url = format!("postgres://user:{password}@host/db");
            assert_eq!("postgres://<redacted>", redact_connection_string(&url));
        }
    }

    #[test]
    fn leaves_string_without_credentials() {
        assert_eq!(
            "postgres://localhost/db",
            redact_connection_string("postgres://localhost/db")
        );
    }

    #[test]
    fn redacts_unparseable_string_completely() {
        assert_eq!(
            "<redacted>",
            redact_connection_string("host=localhost password=secret")
        );
    }
}
