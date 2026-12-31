use crate::time::utc_now;
use jiff::civil::DateTime;
use std::str::FromStr;

use crate::{
    EncryptionKey, TenetError, postgresql::dbstorage::DbStorage, storage_type::StorageType,
};

/// Where the data of an application lives.
///
/// `connection_string` usually holds credentials: it is stored encrypted,
/// redacted in `Debug` output and left out when serializing. It can still be
/// deserialized, so it can be taken from a request.
#[derive(Clone, serde_derive::Serialize, serde_derive::Deserialize)]
pub struct Storage {
    /// Identifier, assigned when the record is stored.
    pub id: uuid::Uuid,
    /// The kind of storage.
    pub storage_type: StorageType,
    /// File path, for file storages; relative to the storage root.
    pub path: Option<String>,
    #[serde(skip_serializing, default)]
    /// PostgreSQL connection string, stored encrypted.
    pub connection_string: Option<String>,
    /// Schema name, for schema storages.
    pub schema: Option<String>,
    /// Table name prefix, for prefix storages.
    pub table_prefix: Option<String>,
    /// When the record was created (UTC).
    #[serde(serialize_with = "crate::time::serialize")]
    pub created_at: DateTime,
    /// When the record last changed (UTC).
    #[serde(serialize_with = "crate::time::serialize_option")]
    pub updated_at: Option<DateTime>,
    /// The tenant the record belongs to.
    pub db_tenant_id: uuid::Uuid,
}

impl std::fmt::Debug for Storage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Storage")
            .field("id", &self.id)
            .field("storage_type", &self.storage_type)
            .field("path", &self.path)
            .field(
                "connection_string",
                &self.connection_string.as_ref().map(|_| "<redacted>"),
            )
            .field("schema", &self.schema)
            .field("table_prefix", &self.table_prefix)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .field("db_tenant_id", &self.db_tenant_id)
            .finish()
    }
}

impl Storage {
    /// Builds the public type, decrypting the connection string.
    pub(crate) fn from_db(
        value: &DbStorage,
        key: Option<&EncryptionKey>,
    ) -> Result<Self, TenetError> {
        let storage_type = StorageType::from_str(&value.storage_type).map_err(|_| {
            TenetError::InvalidData(format!("unknown storage_type {:?}", value.storage_type))
        })?;
        let connection_string = match &value.connection_string {
            Some(encrypted) => {
                let key = key.ok_or(TenetError::EncryptionKeyRequired)?;
                Some(key.decrypt(encrypted, &value.context())?)
            }
            None => None,
        };
        Ok(Storage {
            id: value.id,
            storage_type,
            path: value.path.clone(),
            connection_string,
            schema: value.schema.clone(),
            table_prefix: value.table_prefix.clone(),
            created_at: value.created_at,
            updated_at: value.updated_at,
            db_tenant_id: value.db_tenant_id,
        })
    }
}

impl Storage {
    /// A JSON file storage, to pass to [`crate::Tenant::add_storage`].
    pub fn new_json_file(path: impl Into<String>, tenant_id: uuid::Uuid) -> Self {
        Storage {
            id: uuid::Uuid::new_v4(),
            storage_type: StorageType::JsonFile,
            path: Some(path.into()),
            connection_string: None,
            schema: None,
            table_prefix: None,
            created_at: utc_now(),
            updated_at: None,
            db_tenant_id: tenant_id,
        }
    }

    /// A SQLite database storage.
    pub fn new_sqlite_database(path: impl Into<String>, tenant_id: uuid::Uuid) -> Self {
        Storage {
            id: uuid::Uuid::new_v4(),
            storage_type: StorageType::SqliteDatabase,
            path: Some(path.into()),
            connection_string: None,
            schema: None,
            table_prefix: None,
            created_at: utc_now(),
            updated_at: None,
            db_tenant_id: tenant_id,
        }
    }

    /// A PostgreSQL database storage.
    pub fn new_postgresql_database(
        connection_string: impl Into<String>,
        tenant_id: uuid::Uuid,
    ) -> Self {
        Storage {
            id: uuid::Uuid::new_v4(),
            storage_type: StorageType::PostgreSqlDatabase,
            path: None,
            connection_string: Some(connection_string.into()),
            schema: None,
            table_prefix: None,
            created_at: utc_now(),
            updated_at: None,
            db_tenant_id: tenant_id,
        }
    }

    /// A PostgreSQL schema storage.
    pub fn new_postgresql_schema(
        connection_string: impl Into<String>,
        schema: impl Into<String>,
        tenant_id: uuid::Uuid,
    ) -> Self {
        Storage {
            id: uuid::Uuid::new_v4(),
            storage_type: StorageType::PostgreSqlSchema,
            path: None,
            connection_string: Some(connection_string.into()),
            schema: Some(schema.into()),
            table_prefix: None,
            created_at: utc_now(),
            updated_at: None,
            db_tenant_id: tenant_id,
        }
    }

    /// A PostgreSQL table prefix storage.
    pub fn new_postgresql_table_prefix(
        connection_string: impl Into<String>,
        table_prefix: impl Into<String>,
        tenant_id: uuid::Uuid,
    ) -> Self {
        Storage {
            id: uuid::Uuid::new_v4(),
            storage_type: StorageType::PostgreSqlTablePrefix,
            path: None,
            connection_string: Some(connection_string.into()),
            schema: None,
            table_prefix: Some(table_prefix.into()),
            created_at: utc_now(),
            updated_at: None,
            db_tenant_id: tenant_id,
        }
    }
}
