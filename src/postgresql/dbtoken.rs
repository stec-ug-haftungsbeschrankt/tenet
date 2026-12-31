use crate::time::utc_now;
use diesel::prelude::*;
use diesel_async::RunQueryDsl;
use jiff::civil::DateTime;
use jiff_diesel::ToDiesel;
use uuid::Uuid;

use super::database::{self, Pool};
use crate::TenetError;
use crate::schema::user_tokens;

/// What a single-use token may be used for.
#[derive(Debug, Clone, Copy)]
pub enum Purpose {
    VerifyEmail,
    ResetPassword,
    SecondFactor,
}

impl Purpose {
    fn name(self) -> &'static str {
        match self {
            Purpose::VerifyEmail => "verify_email",
            Purpose::ResetPassword => "reset_password",
            Purpose::SecondFactor => "second_factor",
        }
    }
}

#[derive(Insertable)]
#[diesel(table_name = user_tokens)]
struct DbToken<'a> {
    id: Uuid,
    purpose: &'a str,
    token_hash: &'a [u8],
    #[diesel(deserialize_as = jiff_diesel::DateTime, serialize_as = jiff_diesel::DateTime)]
    created_at: DateTime,
    #[diesel(deserialize_as = jiff_diesel::DateTime, serialize_as = jiff_diesel::DateTime)]
    expires_at: DateTime,
    user_id: Uuid,
    db_tenant_id: Uuid,
}

/// Stores a token. Earlier tokens of the user for the same purpose stop working.
pub async fn create(
    pool: &Pool,
    tenant_id: Uuid,
    user_id: Uuid,
    purpose: Purpose,
    token_hash: &[u8],
    expires_at: DateTime,
) -> Result<(), TenetError> {
    let mut connection = database::connection(pool).await?;
    diesel::delete(
        user_tokens::table
            .filter(user_tokens::user_id.eq(user_id))
            .filter(user_tokens::db_tenant_id.eq(tenant_id))
            .filter(user_tokens::purpose.eq(purpose.name())),
    )
    .execute(&mut *connection)
    .await?;
    diesel::insert_into(user_tokens::table)
        .values(DbToken {
            id: Uuid::new_v4(),
            purpose: purpose.name(),
            token_hash,
            created_at: utc_now(),
            expires_at,
            user_id,
            db_tenant_id: tenant_id,
        })
        .execute(&mut *connection)
        .await?;
    Ok(())
}

/// Removes a valid token and returns its user. Of concurrent calls with the
/// same token only one succeeds.
pub async fn consume(
    pool: &Pool,
    tenant_id: Uuid,
    purpose: Purpose,
    token_hash: &[u8],
) -> Result<Uuid, TenetError> {
    let mut connection = database::connection(pool).await?;
    let user_id = diesel::delete(
        user_tokens::table
            .filter(user_tokens::token_hash.eq(token_hash))
            .filter(user_tokens::db_tenant_id.eq(tenant_id))
            .filter(user_tokens::purpose.eq(purpose.name()))
            .filter(user_tokens::expires_at.gt(utc_now().to_diesel())),
    )
    .returning(user_tokens::user_id)
    .get_result(&mut *connection)
    .await?;
    Ok(user_id)
}

/// The user of a valid token, which stays usable.
pub async fn find(
    pool: &Pool,
    tenant_id: Uuid,
    purpose: Purpose,
    token_hash: &[u8],
) -> Result<Uuid, TenetError> {
    let mut connection = database::connection(pool).await?;
    let user_id = user_tokens::table
        .filter(user_tokens::token_hash.eq(token_hash))
        .filter(user_tokens::db_tenant_id.eq(tenant_id))
        .filter(user_tokens::purpose.eq(purpose.name()))
        .filter(user_tokens::expires_at.gt(utc_now().to_diesel()))
        .select(user_tokens::user_id)
        .first(&mut *connection)
        .await?;
    Ok(user_id)
}

/// Invalidates all tokens of a user.
pub async fn delete_for_user(pool: &Pool, user_id: Uuid) -> Result<(), TenetError> {
    let mut connection = database::connection(pool).await?;
    diesel::delete(user_tokens::table.filter(user_tokens::user_id.eq(user_id)))
        .execute(&mut *connection)
        .await?;
    Ok(())
}
