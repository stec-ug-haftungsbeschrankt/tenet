use chrono::{NaiveDateTime, Utc};
use diesel::prelude::*;
use diesel_async::RunQueryDsl;
use uuid::Uuid;

use super::database::{self, Pool};
use super::require_affected;
use crate::TenetError;
use crate::schema::sessions;

#[derive(Queryable, Selectable)]
#[diesel(table_name = sessions)]
pub struct DbSession {
    pub id: Uuid,
    pub created_at: NaiveDateTime,
    pub expires_at: NaiveDateTime,
    pub user_id: Uuid,
}

pub async fn create(
    pool: &Pool,
    tenant_id: Uuid,
    user_id: Uuid,
    token_hash: &[u8],
    expires_at: NaiveDateTime,
) -> Result<DbSession, TenetError> {
    let mut connection = database::connection(pool).await?;
    let session = diesel::insert_into(sessions::table)
        .values((
            sessions::id.eq(Uuid::new_v4()),
            sessions::token_hash.eq(token_hash),
            sessions::created_at.eq(Utc::now().naive_utc()),
            sessions::expires_at.eq(expires_at),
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
        .filter(sessions::expires_at.gt(Utc::now().naive_utc()))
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
        .filter(sessions::expires_at.gt(Utc::now().naive_utc()))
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
