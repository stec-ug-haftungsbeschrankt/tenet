use crate::time::utc_now;
use diesel::prelude::*;
use diesel_async::RunQueryDsl;
use jiff::civil::DateTime;
use jiff_diesel::ToDiesel;
use uuid::Uuid;

use super::database::{self, Pool};
use super::require_affected;
use crate::TenetError;
use crate::schema::sessions;

#[derive(Queryable, Selectable)]
#[diesel(table_name = sessions)]
pub struct DbSession {
    pub id: Uuid,
    #[diesel(deserialize_as = jiff_diesel::DateTime, serialize_as = jiff_diesel::DateTime)]
    pub created_at: DateTime,
    #[diesel(deserialize_as = jiff_diesel::DateTime, serialize_as = jiff_diesel::DateTime)]
    pub expires_at: DateTime,
    pub user_id: Uuid,
}

pub async fn create(
    pool: &Pool,
    tenant_id: Uuid,
    user_id: Uuid,
    token_hash: &[u8],
    expires_at: DateTime,
) -> Result<DbSession, TenetError> {
    let mut connection = database::connection(pool).await?;
    let session = diesel::insert_into(sessions::table)
        .values((
            sessions::id.eq(Uuid::new_v4()),
            sessions::token_hash.eq(token_hash),
            sessions::created_at.eq(utc_now().to_diesel()),
            sessions::expires_at.eq(expires_at.to_diesel()),
            sessions::user_id.eq(user_id),
            sessions::db_tenant_id.eq(tenant_id),
        ))
        .returning(DbSession::as_returning())
        .get_result(&mut *connection)
        .await?;
    Ok(session)
}

/// The unexpired session with this token.
pub async fn find(
    pool: &Pool,
    tenant_id: Uuid,
    token_hash: &[u8],
) -> Result<DbSession, TenetError> {
    let mut connection = database::connection(pool).await?;
    let session = sessions::table
        .filter(sessions::token_hash.eq(token_hash))
        .filter(sessions::db_tenant_id.eq(tenant_id))
        .filter(sessions::expires_at.gt(utc_now().to_diesel()))
        .select(DbSession::as_select())
        .first(&mut *connection)
        .await?;
    Ok(session)
}

pub async fn find_by_user(
    pool: &Pool,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<DbSession>, TenetError> {
    let mut connection = database::connection(pool).await?;
    let sessions = sessions::table
        .filter(sessions::user_id.eq(user_id))
        .filter(sessions::db_tenant_id.eq(tenant_id))
        .filter(sessions::expires_at.gt(utc_now().to_diesel()))
        .order((sessions::created_at, sessions::id))
        .select(DbSession::as_select())
        .load(&mut *connection)
        .await?;
    Ok(sessions)
}

pub async fn delete(pool: &Pool, tenant_id: Uuid, id: Uuid) -> Result<(), TenetError> {
    let mut connection = database::connection(pool).await?;
    let affected = diesel::delete(
        sessions::table
            .filter(sessions::id.eq(id))
            .filter(sessions::db_tenant_id.eq(tenant_id)),
    )
    .execute(&mut *connection)
    .await?;
    require_affected(affected)
}

pub async fn delete_for_user(
    pool: &Pool,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<(), TenetError> {
    let mut connection = database::connection(pool).await?;
    diesel::delete(
        sessions::table
            .filter(sessions::user_id.eq(user_id))
            .filter(sessions::db_tenant_id.eq(tenant_id)),
    )
    .execute(&mut *connection)
    .await?;
    Ok(())
}
