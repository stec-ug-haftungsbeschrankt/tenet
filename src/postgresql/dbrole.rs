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
use crate::schema::roles;

#[derive(Debug, Serialize, Deserialize, PartialEq, AsChangeset)]
#[diesel(belongs_to(DbTenant))]
#[diesel(table_name = roles)]
pub struct DbRoleMessage {
    pub role_type: String,
    pub user_id: uuid::Uuid,
    pub application_id: uuid::Uuid,
    pub db_tenant_id: uuid::Uuid,
}

#[derive(
    Debug, Serialize, Deserialize, Identifiable, Associations, PartialEq, Queryable, Insertable,
)]
#[diesel(belongs_to(DbTenant))]
#[diesel(table_name = roles)]
pub struct DbRole {
    pub id: uuid::Uuid,
    pub role_type: String,
    pub user_id: uuid::Uuid,
    pub application_id: uuid::Uuid,
    #[diesel(deserialize_as = jiff_diesel::DateTime, serialize_as = jiff_diesel::DateTime)]
    pub created_at: DateTime,
    #[diesel(deserialize_as = jiff_diesel::NullableDateTime, serialize_as = jiff_diesel::NullableDateTime)]
    pub updated_at: Option<DateTime>,
    pub db_tenant_id: uuid::Uuid,
}

impl From<DbRoleMessage> for DbRole {
    fn from(role: DbRoleMessage) -> Self {
        DbRole {
            id: Uuid::new_v4(),
            role_type: role.role_type,
            user_id: role.user_id,
            application_id: role.application_id,
            created_at: utc_now(),
            updated_at: None,
            db_tenant_id: role.db_tenant_id,
        }
    }
}

impl DbRole {
    pub async fn find_by_tenant(
        pool: &Pool,
        tenant_id: Uuid,
        page: Option<Page>,
    ) -> Result<Vec<Self>, TenetError> {
        let (limit, offset) = Page::bounds(page);
        let mut connection = database::connection(pool).await?;
        let rows = roles::table
            .filter(roles::db_tenant_id.eq(tenant_id))
            .order((roles::created_at, roles::id))
            .limit(limit)
            .offset(offset)
            .load(&mut *connection)
            .await?;
        Ok(rows)
    }

    pub async fn find_by_user(
        pool: &Pool,
        tenant_id: Uuid,
        user_id: Uuid,
    ) -> Result<Vec<Self>, TenetError> {
        let mut connection = database::connection(pool).await?;
        let roles = roles::table
            .filter(roles::db_tenant_id.eq(tenant_id))
            .filter(roles::user_id.eq(user_id))
            .load(&mut *connection)
            .await?;
        Ok(roles)
    }

    pub async fn find_by_application(
        pool: &Pool,
        tenant_id: Uuid,
        application_id: Uuid,
    ) -> Result<Vec<Self>, TenetError> {
        let mut connection = database::connection(pool).await?;
        let roles = roles::table
            .filter(roles::db_tenant_id.eq(tenant_id))
            .filter(roles::application_id.eq(application_id))
            .load(&mut *connection)
            .await?;
        Ok(roles)
    }

    pub async fn find(pool: &Pool, tenant_id: uuid::Uuid, id: Uuid) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool).await?;
        let role = roles::table
            .filter(roles::id.eq(id))
            .filter(roles::db_tenant_id.eq(tenant_id))
            .first(&mut *connection)
            .await?;
        Ok(role)
    }

    pub async fn create(pool: &Pool, role: DbRoleMessage) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool).await?;

        let new_role = DbRole::from(role);

        let db_role = diesel::insert_into(roles::table)
            .values(new_role)
            .get_result(&mut *connection)
            .await?;
        Ok(db_role)
    }

    /// Updates a record of the given tenant. The record cannot be moved to another tenant.
    pub async fn update(
        pool: &Pool,
        tenant_id: Uuid,
        id: Uuid,
        mut role: DbRoleMessage,
    ) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool).await?;
        role.db_tenant_id = tenant_id;

        diesel::update(roles::table)
            .filter(roles::id.eq(id))
            .filter(roles::db_tenant_id.eq(tenant_id))
            .set(role)
            .get_result(&mut *connection)
            .await
            .optional()?
            .ok_or(TenetError::NotFoundError)
    }

    /// Deletes a record of the given tenant.
    pub async fn delete(pool: &Pool, tenant_id: Uuid, id: Uuid) -> Result<(), TenetError> {
        let mut connection = database::connection(pool).await?;

        let affected = diesel::delete(
            roles::table
                .filter(roles::id.eq(id))
                .filter(roles::db_tenant_id.eq(tenant_id)),
        )
        .execute(&mut *connection)
        .await?;
        require_affected(affected)
    }
}
