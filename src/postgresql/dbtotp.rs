use crate::time::utc_now;
use diesel::prelude::*;
use diesel_async::RunQueryDsl;
use jiff_diesel::ToDiesel;
use uuid::Uuid;

use super::database::{self, Pool};
use crate::TenetError;
use crate::schema::{recovery_codes, totp};

#[derive(Queryable, Selectable)]
#[diesel(table_name = totp)]
pub struct DbTotp {
    pub secret: String,
    pub confirmed: bool,
}

pub async fn find(
    pool: &Pool,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Option<DbTotp>, TenetError> {
    let mut connection = database::connection(pool).await?;
    let found = totp::table
        .filter(totp::user_id.eq(user_id))
        .filter(totp::db_tenant_id.eq(tenant_id))
        .select(DbTotp::as_select())
        .first(&mut *connection)
        .await
        .optional()?;
    Ok(found)
}

/// Stores a new, unconfirmed secret. A confirmed one is never replaced.
pub async fn enroll(
    pool: &Pool,
    tenant_id: Uuid,
    user_id: Uuid,
    secret: &str,
) -> Result<(), TenetError> {
    let mut connection = database::connection(pool).await?;
    diesel::delete(
        totp::table
            .filter(totp::user_id.eq(user_id))
            .filter(totp::db_tenant_id.eq(tenant_id))
            .filter(totp::confirmed.eq(false)),
    )
    .execute(&mut *connection)
    .await?;
    diesel::insert_into(totp::table)
        .values((
            totp::user_id.eq(user_id),
            totp::db_tenant_id.eq(tenant_id),
            totp::secret.eq(secret),
            totp::created_at.eq(utc_now().to_diesel()),
        ))
        .execute(&mut *connection)
        .await?;
    Ok(())
}

/// Records that the code of `step` was used, and confirms the enrolment.
/// `false` if this or a later code has been used already.
pub async fn use_step(
    pool: &Pool,
    tenant_id: Uuid,
    user_id: Uuid,
    step: i64,
) -> Result<bool, TenetError> {
    let mut connection = database::connection(pool).await?;
    let affected = diesel::update(totp::table)
        .filter(totp::user_id.eq(user_id))
        .filter(totp::db_tenant_id.eq(tenant_id))
        .filter(totp::last_step.is_null().or(totp::last_step.lt(step)))
        .set((totp::last_step.eq(step), totp::confirmed.eq(true)))
        .execute(&mut *connection)
        .await?;
    Ok(affected == 1)
}

pub async fn replace_recovery_codes(
    pool: &Pool,
    tenant_id: Uuid,
    user_id: Uuid,
    hashes: &[Vec<u8>],
) -> Result<(), TenetError> {
    let mut connection = database::connection(pool).await?;
    diesel::delete(recovery_codes::table.filter(recovery_codes::user_id.eq(user_id)))
        .execute(&mut *connection)
        .await?;
    let rows: Vec<_> = hashes
        .iter()
        .map(|hash| {
            (
                recovery_codes::user_id.eq(user_id),
                recovery_codes::db_tenant_id.eq(tenant_id),
                recovery_codes::code_hash.eq(hash),
            )
        })
        .collect();
    diesel::insert_into(recovery_codes::table)
        .values(rows)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

/// Removes a recovery code; `false` if the user has no such code.
pub async fn use_recovery_code(
    pool: &Pool,
    tenant_id: Uuid,
    user_id: Uuid,
    hash: &[u8],
) -> Result<bool, TenetError> {
    let mut connection = database::connection(pool).await?;
    let affected = diesel::delete(
        recovery_codes::table
            .filter(recovery_codes::user_id.eq(user_id))
            .filter(recovery_codes::db_tenant_id.eq(tenant_id))
            .filter(recovery_codes::code_hash.eq(hash)),
    )
    .execute(&mut *connection)
    .await?;
    Ok(affected == 1)
}

pub async fn delete(
    pool: &Pool,
    tenant_id: Uuid,
    user_id: Uuid,
    keep_recovery_codes: bool,
) -> Result<(), TenetError> {
    let mut connection = database::connection(pool).await?;
    if !keep_recovery_codes {
        diesel::delete(
            recovery_codes::table
                .filter(recovery_codes::user_id.eq(user_id))
                .filter(recovery_codes::db_tenant_id.eq(tenant_id)),
        )
        .execute(&mut *connection)
        .await?;
    }
    diesel::delete(
        totp::table
            .filter(totp::user_id.eq(user_id))
            .filter(totp::db_tenant_id.eq(tenant_id)),
    )
    .execute(&mut *connection)
    .await?;
    Ok(())
}
