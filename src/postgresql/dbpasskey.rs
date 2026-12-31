use diesel::prelude::*;
use diesel_async::RunQueryDsl;
use jiff::civil::DateTime;
use uuid::Uuid;

use super::database::{self, Pool};
use super::require_affected;
use crate::TenetError;
use crate::schema::passkeys;

#[derive(Queryable, Selectable)]
#[diesel(table_name = passkeys)]
pub struct DbPasskey {
    pub id: Uuid,
    pub name: String,
    #[cfg_attr(not(feature = "webauthn"), allow(dead_code))]
    pub credential: String,
    #[diesel(deserialize_as = jiff_diesel::DateTime, serialize_as = jiff_diesel::DateTime)]
    pub created_at: DateTime,
    #[diesel(deserialize_as = jiff_diesel::NullableDateTime, serialize_as = jiff_diesel::NullableDateTime)]
    pub last_used_at: Option<DateTime>,
}

pub async fn find_by_user(
    pool: &Pool,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<DbPasskey>, TenetError> {
    let mut connection = database::connection(pool).await?;
    let rows = passkeys::table
        .filter(passkeys::user_id.eq(user_id))
        .filter(passkeys::db_tenant_id.eq(tenant_id))
        .order((passkeys::created_at, passkeys::id))
        .select(DbPasskey::as_select())
        .load(&mut *connection)
        .await?;
    Ok(rows)
}

pub async fn delete(
    pool: &Pool,
    tenant_id: Uuid,
    user_id: Uuid,
    id: Uuid,
) -> Result<(), TenetError> {
    let mut connection = database::connection(pool).await?;
    let affected = diesel::delete(
        passkeys::table
            .filter(passkeys::id.eq(id))
            .filter(passkeys::user_id.eq(user_id))
            .filter(passkeys::db_tenant_id.eq(tenant_id)),
    )
    .execute(&mut *connection)
    .await?;
    require_affected(affected)
}
