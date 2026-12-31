use crate::time::utc_now;
use argon2::Config;
use diesel::prelude::*;
use diesel::{self, Insertable, Queryable};
use diesel_async::RunQueryDsl;
use jiff::civil::DateTime;
use jiff_diesel::ToDiesel;
use rand::RngExt;
use uuid::Uuid;

use super::database::Pool;
use super::dbtenant::DbTenant;
use super::{database, require_affected};
use crate::TenetError;
use crate::page::Page;
use crate::schema::users;
use crate::validation::normalize_email;

pub struct DbUserMessage {
    pub email: String,
    pub email_verified: bool,
    pub password: String,
    pub encryption_mode: String,
    pub full_name: String,
    pub db_tenant_id: uuid::Uuid,
}

/// Start of every hash made with the current parameters (`Config::default()`:
/// Argon2id, 19 MiB, two passes, one lane, as recommended by OWASP).
const HASH_PREFIX: &str = "$argon2id$v=19$m=19456,t=2,p=1$";

fn hash(password: &str) -> Result<String, TenetError> {
    let salt: [u8; 32] = rand::rng().random();
    Ok(argon2::hash_encoded(
        password.as_bytes(),
        &salt,
        &Config::default(),
    )?)
}

async fn hash_async(password: String) -> Result<String, TenetError> {
    database::blocking(move || hash(&password)).await
}

// Deliberately neither `Debug` nor `Serialize`: `password` holds the hash.
#[derive(Identifiable, Associations, PartialEq, Queryable, Insertable)]
#[diesel(belongs_to(DbTenant))]
#[diesel(table_name = users)]
pub struct DbUser {
    pub id: uuid::Uuid,
    pub email: String,
    pub email_verified: bool,
    pub password: String,
    pub encryption_mode: String,
    pub full_name: String,
    #[diesel(deserialize_as = jiff_diesel::DateTime, serialize_as = jiff_diesel::DateTime)]
    pub created_at: DateTime,
    #[diesel(deserialize_as = jiff_diesel::NullableDateTime, serialize_as = jiff_diesel::NullableDateTime)]
    pub updated_at: Option<DateTime>,
    pub db_tenant_id: uuid::Uuid,
    pub disabled: bool,
    pub failed_logins: i32,
    #[diesel(deserialize_as = jiff_diesel::NullableDateTime, serialize_as = jiff_diesel::NullableDateTime)]
    pub locked_until: Option<DateTime>,
}

impl From<DbUserMessage> for DbUser {
    fn from(user: DbUserMessage) -> Self {
        DbUser {
            id: Uuid::new_v4(),
            email: user.email,
            email_verified: user.email_verified,
            password: user.password,
            encryption_mode: user.encryption_mode,
            full_name: user.full_name,
            created_at: utc_now(),
            updated_at: None,
            db_tenant_id: user.db_tenant_id,
            disabled: false,
            failed_logins: 0,
            locked_until: None,
        }
    }
}

impl DbUser {
    pub async fn find_by_tenant(
        pool: &Pool,
        tenant_id: Uuid,
        page: Option<Page>,
    ) -> Result<Vec<Self>, TenetError> {
        let (limit, offset) = Page::bounds(page);
        let mut connection = database::connection(pool).await?;
        let rows = users::table
            .filter(users::db_tenant_id.eq(tenant_id))
            .order((users::created_at, users::id))
            .limit(limit)
            .offset(offset)
            .load(&mut *connection)
            .await?;
        Ok(rows)
    }

    pub async fn find(
        pool: &Pool,
        tenant_id: uuid::Uuid,
        user_id: Uuid,
    ) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool).await?;
        let user = users::table
            .filter(users::id.eq(user_id))
            .filter(users::db_tenant_id.eq(tenant_id))
            .first(&mut *connection)
            .await?;
        Ok(user)
    }

    /// The accounts with this address, at most one per tenant.
    pub async fn find_all_by_email(pool: &Pool, email: String) -> Result<Vec<Self>, TenetError> {
        let email = normalize_email(&email);
        let mut connection = database::connection(pool).await?;
        let users = users::table
            .filter(users::email.eq(email))
            .load(&mut *connection)
            .await?;
        Ok(users)
    }

    pub async fn find_by_tenant_and_email(
        pool: &Pool,
        tenant_id: uuid::Uuid,
        email: String,
    ) -> Result<Self, TenetError> {
        let email = normalize_email(&email);
        let mut connection = database::connection(pool).await?;
        let user = users::table
            .filter(users::db_tenant_id.eq(tenant_id))
            .filter(users::email.eq(email))
            .first(&mut *connection)
            .await?;
        Ok(user)
    }

    pub async fn create(pool: &Pool, user: DbUserMessage) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool).await?;

        let mut new_user = DbUser::from(user);
        new_user.password = hash_async(new_user.password).await?;

        let db_user = diesel::insert_into(users::table)
            .values(new_user)
            .get_result(&mut *connection)
            .await?;
        Ok(db_user)
    }

    /// Marks the e-mail address of a user of the given tenant as verified.
    pub async fn set_verified(pool: &Pool, tenant_id: Uuid, id: Uuid) -> Result<(), TenetError> {
        let mut connection = database::connection(pool).await?;

        let affected = diesel::update(users::table)
            .filter(users::id.eq(id))
            .filter(users::db_tenant_id.eq(tenant_id))
            .set(users::email_verified.eq(true))
            .execute(&mut *connection)
            .await?;
        require_affected(affected)
    }

    /// Replaces the password of a user of the given tenant.
    pub async fn set_password(
        pool: &Pool,
        tenant_id: Uuid,
        id: Uuid,
        password: &str,
    ) -> Result<(), TenetError> {
        let hashed = hash_async(password.to_string()).await?;
        let mut connection = database::connection(pool).await?;

        let affected = diesel::update(users::table)
            .filter(users::id.eq(id))
            .filter(users::db_tenant_id.eq(tenant_id))
            .set(users::password.eq(hashed))
            .execute(&mut *connection)
            .await?;
        require_affected(affected)
    }

    pub async fn set_full_name(
        pool: &Pool,
        tenant_id: Uuid,
        id: Uuid,
        full_name: &str,
    ) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool).await?;

        let user = diesel::update(users::table)
            .filter(users::id.eq(id))
            .filter(users::db_tenant_id.eq(tenant_id))
            .set(users::full_name.eq(full_name))
            .get_result(&mut *connection)
            .await?;
        Ok(user)
    }

    /// Changes the address, which is then no longer verified. Setting the
    /// current address again keeps the verification.
    pub async fn set_email(
        pool: &Pool,
        tenant_id: Uuid,
        id: Uuid,
        email: &str,
    ) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool).await?;

        let changed = diesel::update(users::table)
            .filter(users::id.eq(id))
            .filter(users::db_tenant_id.eq(tenant_id))
            .filter(users::email.ne(email))
            .set((users::email.eq(email), users::email_verified.eq(false)))
            .get_result(&mut *connection)
            .await
            .optional()?;
        match changed {
            Some(user) => Ok(user),
            None => {
                // Release the connection before asking the pool for one.
                drop(connection);
                Self::find(pool, tenant_id, id).await
            }
        }
    }

    pub async fn set_disabled(
        pool: &Pool,
        tenant_id: Uuid,
        id: Uuid,
        disabled: bool,
    ) -> Result<(), TenetError> {
        let mut connection = database::connection(pool).await?;
        let affected = diesel::update(users::table)
            .filter(users::id.eq(id))
            .filter(users::db_tenant_id.eq(tenant_id))
            .set(users::disabled.eq(disabled))
            .execute(&mut *connection)
            .await?;
        require_affected(affected)
    }

    /// Forgets failed logins and lifts a lockout.
    pub async fn clear_failures(pool: &Pool, tenant_id: Uuid, id: Uuid) -> Result<(), TenetError> {
        let mut connection = database::connection(pool).await?;
        let affected = diesel::update(users::table)
            .filter(users::id.eq(id))
            .filter(users::db_tenant_id.eq(tenant_id))
            .set((
                users::failed_logins.eq(0),
                users::locked_until.eq(None::<jiff_diesel::DateTime>),
            ))
            .execute(&mut *connection)
            .await?;
        require_affected(affected)
    }

    /// Counts a failed login and locks the account when `max_attempts` is
    /// reached. One statement, so concurrent attempts are all counted.
    pub async fn record_failure(
        pool: &Pool,
        id: Uuid,
        max_attempts: i32,
        locked_until: DateTime,
    ) -> Result<(), TenetError> {
        let mut connection = database::connection(pool).await?;
        diesel::sql_query(
            "UPDATE users SET
                failed_logins = CASE WHEN failed_logins + 1 >= $2 THEN 0 ELSE failed_logins + 1 END,
                locked_until = CASE WHEN failed_logins + 1 >= $2 THEN $3 ELSE locked_until END
             WHERE id = $1",
        )
        .bind::<diesel::sql_types::Uuid, _>(id)
        .bind::<diesel::sql_types::Integer, _>(max_attempts)
        .bind::<diesel::sql_types::Timestamp, _>(locked_until.to_diesel())
        .execute(&mut *connection)
        .await?;
        Ok(())
    }

    pub fn is_locked(&self) -> bool {
        self.locked_until.is_some_and(|until| until > utc_now())
    }

    /// Deletes a user of the given tenant.
    pub async fn delete(pool: &Pool, tenant_id: Uuid, id: Uuid) -> Result<(), TenetError> {
        let mut connection = database::connection(pool).await?;

        let affected = diesel::delete(
            users::table
                .filter(users::id.eq(id))
                .filter(users::db_tenant_id.eq(tenant_id)),
        )
        .execute(&mut *connection)
        .await?;
        require_affected(affected)
    }

    /// Whether the stored hash was made with other than the current parameters.
    pub fn needs_rehash(&self) -> bool {
        !self.password.starts_with(HASH_PREFIX)
    }

    /// Replaces the stored hash with one using the current parameters. Does
    /// nothing if the password was changed since this record was read.
    pub async fn rehash(&self, pool: &Pool, password: &str) -> Result<(), TenetError> {
        let hashed = hash_async(password.to_string()).await?;
        let mut connection = database::connection(pool).await?;
        diesel::update(users::table)
            .filter(users::id.eq(self.id))
            .filter(users::password.eq(&self.password))
            .set(users::password.eq(hashed))
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    /// Costs about as much as [`DbUser::verify_password`], without a user.
    pub async fn spend_verification_time(password: &str) -> Result<(), TenetError> {
        std::hint::black_box(hash_async(password.to_string()).await?);
        Ok(())
    }

    pub async fn verify_password(&self, password: &str) -> Result<bool, TenetError> {
        let (hash, password) = (self.password.clone(), password.to_string());
        database::blocking(move || Ok(argon2::verify_encoded(&hash, password.as_bytes())?)).await
    }
}
