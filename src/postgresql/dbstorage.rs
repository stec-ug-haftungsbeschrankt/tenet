use crate::time::utc_now;
use diesel::prelude::*;
use diesel::result::{DatabaseErrorKind, Error};
use diesel::{self, Insertable, Queryable};
use diesel_async::RunQueryDsl;
use jiff::civil::DateTime;
use uuid::Uuid;

use super::database::Pool;
use super::dbtenant::DbTenant;
use super::{database, require_affected};
use crate::TenetError;
use crate::encryption::{EncryptionKey, PREFIX};
use crate::page::Page;
use crate::schema::storages;

#[derive(PartialEq, AsChangeset)]
#[diesel(belongs_to(DbTenant))]
#[diesel(table_name = storages, treat_none_as_null = true)]
pub struct DbStorageMessage {
    pub storage_type: String,
    pub path: Option<String>,
    pub connection_string: Option<String>,
    pub schema: Option<String>,
    pub table_prefix: Option<String>,
    pub db_tenant_id: uuid::Uuid,
}

#[derive(Identifiable, Associations, PartialEq, Queryable, Insertable)]
#[diesel(belongs_to(DbTenant))]
#[diesel(table_name = storages)]
pub struct DbStorage {
    pub id: uuid::Uuid,
    pub storage_type: String,
    pub path: Option<String>,
    pub connection_string: Option<String>,
    pub schema: Option<String>,
    pub table_prefix: Option<String>,
    #[diesel(deserialize_as = jiff_diesel::DateTime, serialize_as = jiff_diesel::DateTime)]
    pub created_at: DateTime,
    #[diesel(deserialize_as = jiff_diesel::NullableDateTime, serialize_as = jiff_diesel::NullableDateTime)]
    pub updated_at: Option<DateTime>,
    pub db_tenant_id: uuid::Uuid,
}

impl From<DbStorageMessage> for DbStorage {
    fn from(storage: DbStorageMessage) -> Self {
        DbStorage {
            id: uuid::Uuid::new_v4(),
            storage_type: storage.storage_type,
            path: storage.path,
            connection_string: storage.connection_string,
            schema: storage.schema,
            table_prefix: storage.table_prefix,
            created_at: utc_now(),
            updated_at: None,
            db_tenant_id: storage.db_tenant_id,
        }
    }
}

/// Ties an encrypted connection string to its record.
fn context(tenant_id: Uuid, id: Uuid) -> Vec<u8> {
    [tenant_id.into_bytes(), id.into_bytes()].concat()
}

/// Replaces the plain connection string with its encrypted form.
fn encrypt(
    connection_string: &mut Option<String>,
    key: Option<&EncryptionKey>,
    context: &[u8],
) -> Result<(), TenetError> {
    if let Some(plaintext) = connection_string {
        let key = key.ok_or(TenetError::EncryptionKeyRequired)?;
        *plaintext = key.encrypt(plaintext, context)?;
    }
    Ok(())
}

impl DbStorage {
    pub(crate) fn context(&self) -> Vec<u8> {
        context(self.db_tenant_id, self.id)
    }

    /// Encrypts connection strings that were stored in plain text.
    pub async fn encrypt_plaintext(pool: &Pool, key: &EncryptionKey) -> Result<(), TenetError> {
        let mut connection = database::connection(pool).await?;
        let plain: Vec<DbStorage> = storages::table
            .filter(storages::connection_string.not_like(format!("{PREFIX}%")))
            .load(&mut *connection)
            .await?;
        for storage in plain {
            let mut encrypted = storage.connection_string.clone();
            encrypt(&mut encrypted, Some(key), &storage.context())?;
            // Unchanged if someone else wrote the record in the meantime.
            diesel::update(storages::table)
                .filter(storages::id.eq(storage.id))
                .filter(storages::connection_string.eq(&storage.connection_string))
                .set(storages::connection_string.eq(encrypted))
                .execute(&mut *connection)
                .await?;
        }
        Ok(())
    }

    pub async fn find_by_tenant(
        pool: &Pool,
        tenant_id: Uuid,
        page: Option<Page>,
    ) -> Result<Vec<Self>, TenetError> {
        let (limit, offset) = Page::bounds(page);
        let mut connection = database::connection(pool).await?;
        let rows = storages::table
            .filter(storages::db_tenant_id.eq(tenant_id))
            .order((storages::created_at, storages::id))
            .limit(limit)
            .offset(offset)
            .load(&mut *connection)
            .await?;
        Ok(rows)
    }

    pub async fn find(pool: &Pool, tenant_id: uuid::Uuid, id: Uuid) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool).await?;
        let storage = storages::table
            .filter(storages::id.eq(id))
            .filter(storages::db_tenant_id.eq(tenant_id))
            .first(&mut *connection)
            .await?;
        Ok(storage)
    }

    pub async fn create(
        pool: &Pool,
        key: Option<&EncryptionKey>,
        storage: DbStorageMessage,
    ) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool).await?;

        let mut new_storage = DbStorage::from(storage);
        let context = new_storage.context();
        encrypt(&mut new_storage.connection_string, key, &context)?;

        let db_storage = diesel::insert_into(storages::table)
            .values(new_storage)
            .get_result(&mut *connection)
            .await?;
        Ok(db_storage)
    }

    /// Updates a record of the given tenant. The record cannot be moved to another tenant.
    pub async fn update(
        pool: &Pool,
        key: Option<&EncryptionKey>,
        tenant_id: Uuid,
        id: Uuid,
        mut storage: DbStorageMessage,
    ) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool).await?;
        storage.db_tenant_id = tenant_id;
        encrypt(&mut storage.connection_string, key, &context(tenant_id, id))?;

        diesel::update(storages::table)
            .filter(storages::id.eq(id))
            .filter(storages::db_tenant_id.eq(tenant_id))
            .set(storage)
            .get_result(&mut *connection)
            .await
            .optional()?
            .ok_or(TenetError::NotFoundError)
    }

    /// Deletes a record of the given tenant.
    pub async fn delete(pool: &Pool, tenant_id: Uuid, id: Uuid) -> Result<(), TenetError> {
        let mut connection = database::connection(pool).await?;

        let affected = diesel::delete(
            storages::table
                .filter(storages::id.eq(id))
                .filter(storages::db_tenant_id.eq(tenant_id)),
        )
        .execute(&mut *connection)
        .await
        .map_err(|error| match error {
            Error::DatabaseError(DatabaseErrorKind::ForeignKeyViolation, _) => TenetError::InUse,
            other => other.into(),
        })?;
        require_affected(affected)
    }
}
