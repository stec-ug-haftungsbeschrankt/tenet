use chrono::{NaiveDateTime, Utc};
use diesel::prelude::*;
use diesel::result::{DatabaseErrorKind, Error};
use diesel::{self, Insertable, Queryable};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::database::Pool;
use super::dbtenant::DbTenant;
use super::{database, require_affected};
use crate::TenetError;
use crate::schema::storages;

#[derive(Serialize, Deserialize, PartialEq, AsChangeset)]
#[diesel(belongs_to(DbTenant))]
#[diesel(table_name = storages)]
pub struct DbStorageMessage {
    pub storage_type: String,
    pub path: Option<String>,
    pub connection_string: Option<String>,
    pub schema: Option<String>,
    pub table_prefix: Option<String>,
    pub db_tenant_id: Option<uuid::Uuid>,
}

#[derive(
    Debug, Serialize, Deserialize, Identifiable, Associations, PartialEq, Queryable, Insertable,
)]
#[diesel(belongs_to(DbTenant))]
#[diesel(table_name = storages)]
pub struct DbStorage {
    pub id: uuid::Uuid,
    pub storage_type: String,
    pub path: Option<String>,
    pub connection_string: Option<String>,
    pub schema: Option<String>,
    pub table_prefix: Option<String>,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
    pub db_tenant_id: Option<uuid::Uuid>,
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
            created_at: Utc::now().naive_utc(),
            updated_at: None,
            db_tenant_id: storage.db_tenant_id,
        }
    }
}

impl DbStorage {
    pub fn find_by_tenant(pool: &Pool, id: Uuid) -> Result<Vec<Self>, TenetError> {
        let mut connection = database::connection(pool)?;
        let storages = storages::table
            .filter(storages::db_tenant_id.eq(id))
            .load(&mut connection)?;
        Ok(storages)
    }

    pub fn find(pool: &Pool, tenant_id: uuid::Uuid, id: Uuid) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool)?;
        let storage = storages::table
            .filter(storages::id.eq(id))
            .filter(storages::db_tenant_id.eq(tenant_id))
            .first(&mut connection)?;
        Ok(storage)
    }

    pub fn create(pool: &Pool, storage: DbStorageMessage) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool)?;

        let new_storage = DbStorage::from(storage);

        let db_storage = diesel::insert_into(storages::table)
            .values(new_storage)
            .get_result(&mut connection)?;
        Ok(db_storage)
    }

    /// Updates a record of the given tenant. The record cannot be moved to another tenant.
    #[allow(dead_code)] // no public update API yet, see issue #23
    pub fn update(
        pool: &Pool,
        tenant_id: Uuid,
        id: Uuid,
        mut storage: DbStorageMessage,
    ) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool)?;
        storage.db_tenant_id = Some(tenant_id);

        diesel::update(storages::table)
            .filter(storages::id.eq(id))
            .filter(storages::db_tenant_id.eq(tenant_id))
            .set(storage)
            .get_result(&mut connection)
            .optional()?
            .ok_or(TenetError::NotFoundError)
    }

    /// Deletes a record of the given tenant.
    pub fn delete(pool: &Pool, tenant_id: Uuid, id: Uuid) -> Result<(), TenetError> {
        let mut connection = database::connection(pool)?;

        let affected = diesel::delete(
            storages::table
                .filter(storages::id.eq(id))
                .filter(storages::db_tenant_id.eq(tenant_id)),
        )
        .execute(&mut connection)
        .map_err(|error| match error {
            Error::DatabaseError(DatabaseErrorKind::ForeignKeyViolation, _) => TenetError::InUse,
            other => other.into(),
        })?;
        require_affected(affected)
    }
}
