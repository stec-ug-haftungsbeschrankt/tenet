use crate::time::utc_now;
use diesel::prelude::*;
use diesel::{self, Insertable, Queryable};
use diesel_async::RunQueryDsl;
use jiff::civil::DateTime;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::database::Pool;
use super::dbtenant::DbTenant;
use super::{database, require_affected};
use crate::TenetError;
use crate::page::Page;
use crate::schema::applications;

#[derive(Debug, Serialize, Deserialize, PartialEq, AsChangeset)]
#[diesel(belongs_to(DbTenant))]
#[diesel(table_name = applications, treat_none_as_null = true)]
pub struct DbApplicationMessage {
    pub application_type: String,
    pub storage_id: Option<uuid::Uuid>,
    pub db_tenant_id: uuid::Uuid,
}

#[derive(
    Debug, Serialize, Deserialize, Identifiable, Associations, PartialEq, Queryable, Insertable,
)]
#[diesel(belongs_to(DbTenant))]
#[diesel(table_name = applications)]
pub struct DbApplication {
    pub id: uuid::Uuid,
    pub application_type: String,
    pub storage_id: Option<uuid::Uuid>,
    #[diesel(deserialize_as = jiff_diesel::DateTime, serialize_as = jiff_diesel::DateTime)]
    pub created_at: DateTime,
    #[diesel(deserialize_as = jiff_diesel::NullableDateTime, serialize_as = jiff_diesel::NullableDateTime)]
    pub updated_at: Option<DateTime>,
    pub db_tenant_id: uuid::Uuid,
}

impl From<DbApplicationMessage> for DbApplication {
    fn from(application: DbApplicationMessage) -> Self {
        DbApplication {
            id: Uuid::new_v4(),
            application_type: application.application_type,
            storage_id: application.storage_id,
            created_at: utc_now(),
            updated_at: None,
            db_tenant_id: application.db_tenant_id,
        }
    }
}

impl DbApplication {
    pub async fn find_by_tenant(
        pool: &Pool,
        tenant_id: Uuid,
        page: Option<Page>,
    ) -> Result<Vec<Self>, TenetError> {
        let (limit, offset) = Page::bounds(page);
        let mut connection = database::connection(pool).await?;
        let rows = applications::table
            .filter(applications::db_tenant_id.eq(tenant_id))
            .order((applications::created_at, applications::id))
            .limit(limit)
            .offset(offset)
            .load(&mut *connection)
            .await?;
        Ok(rows)
    }

    pub async fn find(
        pool: &Pool,
        tenant_id: uuid::Uuid,
        application_id: Uuid,
    ) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool).await?;
        let application = applications::table
            .filter(applications::id.eq(application_id))
            .filter(applications::db_tenant_id.eq(tenant_id))
            .first(&mut *connection)
            .await?;
        Ok(application)
    }

    pub async fn create(
        pool: &Pool,
        application: DbApplicationMessage,
    ) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool).await?;

        let new_application = DbApplication::from(application);

        let db_application = diesel::insert_into(applications::table)
            .values(new_application)
            .get_result(&mut *connection)
            .await?;
        Ok(db_application)
    }

    /// Updates a record of the given tenant. The record cannot be moved to another tenant.
    pub async fn update(
        pool: &Pool,
        tenant_id: Uuid,
        id: Uuid,
        mut application: DbApplicationMessage,
    ) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool).await?;
        application.db_tenant_id = tenant_id;

        diesel::update(applications::table)
            .filter(applications::id.eq(id))
            .filter(applications::db_tenant_id.eq(tenant_id))
            .set(application)
            .get_result(&mut *connection)
            .await
            .optional()?
            .ok_or(TenetError::NotFoundError)
    }

    /// Deletes a record of the given tenant.
    pub async fn delete(pool: &Pool, tenant_id: Uuid, id: Uuid) -> Result<(), TenetError> {
        let mut connection = database::connection(pool).await?;

        let affected = diesel::delete(
            applications::table
                .filter(applications::id.eq(id))
                .filter(applications::db_tenant_id.eq(tenant_id)),
        )
        .execute(&mut *connection)
        .await?;
        require_affected(affected)
    }
}
