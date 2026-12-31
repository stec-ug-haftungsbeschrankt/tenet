use crate::time::utc_now;
use diesel::prelude::*;
use diesel::{self, Insertable, Queryable};
use diesel_async::RunQueryDsl;
use jiff::civil::DateTime;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::database::Pool;
use super::{database, require_affected};
use crate::TenetError;
use crate::page::Page;
use crate::schema::tenants;

#[derive(Serialize, Deserialize, AsChangeset)]
#[diesel(table_name = tenants)]
pub struct DbTenantMessage {
    pub title: String,
}

#[derive(Debug, Serialize, Deserialize, Queryable, Insertable)]
#[diesel(table_name = tenants)]
pub struct DbTenant {
    pub id: uuid::Uuid,
    pub title: String,
    #[diesel(deserialize_as = jiff_diesel::DateTime, serialize_as = jiff_diesel::DateTime)]
    pub created_at: DateTime,
    #[diesel(deserialize_as = jiff_diesel::NullableDateTime, serialize_as = jiff_diesel::NullableDateTime)]
    pub updated_at: Option<DateTime>,
}

impl From<DbTenantMessage> for DbTenant {
    fn from(tenant: DbTenantMessage) -> Self {
        DbTenant {
            id: Uuid::new_v4(),
            title: tenant.title,
            created_at: utc_now(),
            updated_at: None,
        }
    }
}

impl DbTenant {
    pub async fn find_all(pool: &Pool, page: Option<Page>) -> Result<Vec<Self>, TenetError> {
        let (limit, offset) = Page::bounds(page);
        let mut connection = database::connection(pool).await?;
        let rows = tenants::table
            .order((tenants::created_at, tenants::id))
            .limit(limit)
            .offset(offset)
            .load(&mut *connection)
            .await?;
        Ok(rows)
    }

    pub async fn find(pool: &Pool, id: Uuid) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool).await?;
        let tenant = tenants::table
            .filter(tenants::id.eq(id))
            .first(&mut *connection)
            .await?;
        Ok(tenant)
    }

    pub async fn find_by_title(pool: &Pool, title: &str) -> Result<Vec<Self>, TenetError> {
        let mut connection = database::connection(pool).await?;
        let rows = tenants::table
            .filter(tenants::title.eq(title))
            .order((tenants::created_at, tenants::id))
            .load(&mut *connection)
            .await?;
        Ok(rows)
    }

    pub async fn create(pool: &Pool, tenant: DbTenantMessage) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool).await?;

        let new_tenant = DbTenant::from(tenant);

        let db_tenant = diesel::insert_into(tenants::table)
            .values(new_tenant)
            .get_result(&mut *connection)
            .await?;
        Ok(db_tenant)
    }

    pub async fn update(
        pool: &Pool,
        id: Uuid,
        tenant: DbTenantMessage,
    ) -> Result<Self, TenetError> {
        let mut conn = database::connection(pool).await?;

        let db_tenant = diesel::update(tenants::table)
            .filter(tenants::id.eq(id))
            .set(tenant)
            .get_result(&mut *conn)
            .await?;
        Ok(db_tenant)
    }

    pub async fn delete(pool: &Pool, id: Uuid) -> Result<(), TenetError> {
        let mut connection = database::connection(pool).await?;

        let res = diesel::delete(tenants::table.filter(tenants::id.eq(id)))
            .execute(&mut *connection)
            .await?;
        require_affected(res)
    }
}
