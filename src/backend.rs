//! Creating the places that storage records describe.

use std::{
    future::Future,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
    pin::Pin,
    sync::Arc,
};

use diesel_async::SimpleAsyncConnection;
use tokio_postgres::error::SqlState;

use crate::{Storage, TenetError, postgresql::database, storage_type::StorageType};

/// The future returned by [`StorageBackend::provision`].
pub type ProvisionFuture<'a> = Pin<Box<dyn Future<Output = Result<(), TenetError>> + Send + 'a>>;

/// Creates and checks the place a [`Storage`] describes. Implement this to
/// replace the [`DefaultStorageBackend`], see
/// [`crate::TenetBuilder::storage_backend`].
pub trait StorageBackend: std::fmt::Debug + Send + Sync {
    /// Makes sure the place exists and is usable. Calling it again must not
    /// change or destroy anything that is already there.
    fn provision<'a>(&'a self, storage: &'a Storage) -> ProvisionFuture<'a>;
}

/// Provisions all [`StorageType`]s:
///
/// | type | effect |
/// |---|---|
/// | `JsonFile` | creates `{}` below the storage root, if the file is missing |
/// | `SqliteDatabase` | creates an empty database file below the storage root |
/// | `PostgreSqlDatabase` | creates the database, if missing |
/// | `PostgreSqlSchema` | creates the schema, if missing |
/// | `PostgreSqlTablePrefix` | checks that the database can be reached |
///
/// PostgreSQL storages are reached with the connection string of the record, so
/// only provision records whose origin you trust.
#[derive(Debug, Default)]
pub struct DefaultStorageBackend {
    root: Option<PathBuf>,
    tls: Option<Arc<rustls::ClientConfig>>,
}

impl DefaultStorageBackend {
    /// `root` is the directory for file storages; without it they cannot be
    /// provisioned. `tls` is as for [`crate::TenetBuilder::tls_config`].
    pub fn new(root: Option<PathBuf>, tls: Option<Arc<rustls::ClientConfig>>) -> Self {
        DefaultStorageBackend { root, tls }
    }

    /// Creates the file, without ever leaving the root or overwriting anything.
    async fn create_file(&self, path: &str, content: &'static [u8]) -> Result<(), TenetError> {
        let root = self
            .root
            .clone()
            .ok_or_else(|| invalid("no storage root is configured"))?;
        let relative = PathBuf::from(path);
        database::blocking(move || create_below(&root, &relative, content)).await
    }

    async fn provision_postgres(&self, storage: &Storage) -> Result<(), TenetError> {
        let url = required(&storage.connection_string, "connection string")?;
        let settings = database::Settings {
            url: url.to_string(),
            tls: self.tls.clone(),
        };

        if storage.storage_type == StorageType::PostgreSqlDatabase {
            return self.create_database(&settings).await;
        }
        let mut connection = database::connect(&settings).await?;
        if storage.storage_type == StorageType::PostgreSqlSchema {
            // Validated as a plain identifier before.
            let schema = required(&storage.schema, "schema")?;
            connection
                .batch_execute(&format!("CREATE SCHEMA IF NOT EXISTS \"{schema}\""))
                .await?;
        }
        Ok(())
    }

    async fn create_database(&self, settings: &database::Settings) -> Result<(), TenetError> {
        let mut config: tokio_postgres::Config = settings
            .url
            .parse()
            .map_err(|_| invalid("connection string cannot be parsed"))?;
        let name = config
            .get_dbname()
            .ok_or_else(|| invalid("connection string names no database"))?
            .to_string();
        identifier("database name", &name)?;

        let Err(error) = database::open(&config, self.tls.as_deref()).await else {
            return Ok(());
        };
        if error.code() != Some(&SqlState::INVALID_CATALOG_NAME) {
            return Err(TenetError::DatabaseConnectionError(database::describe(
                &error,
            )));
        }

        config.dbname("postgres");
        let client = database::open(&config, self.tls.as_deref())
            .await
            .map_err(|e| TenetError::DatabaseConnectionError(database::describe(&e)))?;
        match client
            .batch_execute(&format!("CREATE DATABASE \"{name}\""))
            .await
        {
            // Someone else was faster.
            Err(e) if e.code() == Some(&SqlState::DUPLICATE_DATABASE) => Ok(()),
            result => {
                result.map_err(|e| TenetError::DatabaseConnectionError(database::describe(&e)))
            }
        }
    }
}

impl StorageBackend for DefaultStorageBackend {
    fn provision<'a>(&'a self, storage: &'a Storage) -> ProvisionFuture<'a> {
        Box::pin(async move {
            validate(storage)?;
            match storage.storage_type {
                StorageType::JsonFile => {
                    let path = required(&storage.path, "path")?;
                    self.create_file(path, b"{}\n").await
                }
                // An empty file is an empty SQLite database.
                StorageType::SqliteDatabase => {
                    self.create_file(required(&storage.path, "path")?, b"")
                        .await
                }
                StorageType::PostgreSqlDatabase
                | StorageType::PostgreSqlSchema
                | StorageType::PostgreSqlTablePrefix => self.provision_postgres(storage).await,
            }
        })
    }
}

fn invalid(message: &str) -> TenetError {
    TenetError::Validation(message.to_string())
}

fn required<'a>(value: &'a Option<String>, what: &str) -> Result<&'a str, TenetError> {
    match value.as_deref() {
        Some(value) if !value.trim().is_empty() => Ok(value),
        _ => Err(invalid(&format!(
            "{what} is required for this storage type"
        ))),
    }
}

/// Accepts `^[a-z_][a-z0-9_]{0,62}$`, safe to use as an SQL identifier.
fn identifier(what: &str, value: &str) -> Result<(), TenetError> {
    let mut bytes = value.bytes();
    let first = bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b == b'_');
    let rest = bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if !first || !rest || value.len() > 63 || value.starts_with("pg_") {
        return Err(invalid(&format!(
            "{what} must consist of a-z, 0-9 and _, not start with a digit or pg_, \
             and have at most 63 characters"
        )));
    }
    Ok(())
}

/// Checks that a record has exactly the fields its type needs.
pub(crate) fn validate(storage: &Storage) -> Result<(), TenetError> {
    use StorageType::*;
    let kind = &storage.storage_type;
    let needs = [
        (
            "path",
            &storage.path,
            matches!(kind, JsonFile | SqliteDatabase),
        ),
        (
            "connection string",
            &storage.connection_string,
            matches!(
                kind,
                PostgreSqlDatabase | PostgreSqlSchema | PostgreSqlTablePrefix
            ),
        ),
        ("schema", &storage.schema, *kind == PostgreSqlSchema),
        (
            "table prefix",
            &storage.table_prefix,
            *kind == PostgreSqlTablePrefix,
        ),
    ];
    for (what, value, needed) in needs {
        if needed {
            required(value, what)?;
        } else if value.is_some() {
            return Err(invalid(&format!("{what} does not fit this storage type")));
        }
    }
    if let Some(schema) = &storage.schema {
        identifier("schema", schema)?;
    }
    if let Some(prefix) = &storage.table_prefix {
        identifier("table prefix", prefix)?;
    }
    Ok(())
}

fn create_below(root: &Path, relative: &Path, content: &[u8]) -> Result<(), TenetError> {
    use std::io::Write;

    let plain = relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    let (Some(name), true) = (relative.file_name(), plain) else {
        return Err(invalid(
            "path must be relative and must not contain . or ..",
        ));
    };

    let mut directory = root.canonicalize()?;
    let root = directory.clone();
    for part in relative.parent().into_iter().flat_map(Path::components) {
        directory.push(part);
        match std::fs::create_dir(&directory) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e.into()),
            _ => {}
        }
        // A symbolic link must not lead out of the root.
        if !directory.canonicalize()?.starts_with(&root) {
            return Err(invalid("path leaves the storage root"));
        }
    }

    let file = directory.join(name);
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file)
    {
        Ok(mut created) => Ok(created.write_all(content)?),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            let existing = std::fs::symlink_metadata(&file)?;
            if existing.is_file() {
                Ok(())
            } else {
                Err(invalid("path exists and is not a regular file"))
            }
        }
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_plain_identifiers() {
        for good in ["a", "_a", "shop_1", &"a".repeat(63)] {
            assert!(identifier("x", good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "1a",
            "A",
            "a-b",
            "a b",
            "a\"; DROP TABLE x; --",
            "ä",
            "pg_x",
            &"a".repeat(64),
        ] {
            assert!(identifier("x", bad).is_err(), "{bad}");
        }
    }
}
