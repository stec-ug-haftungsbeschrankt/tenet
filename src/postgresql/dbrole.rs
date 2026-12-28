use chrono::{NaiveDateTime, Utc};
use diesel::prelude::*;
use diesel::{self, Insertable, Queryable};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::database::Pool;
use super::dbtenant::DbTenant;
use super::{database, require_affected};
use crate::TenetError;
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
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
    pub db_tenant_id: uuid::Uuid,
}

impl From<DbRoleMessage> for DbRole {
    fn from(role: DbRoleMessage) -> Self {
        DbRole {
            id: Uuid::new_v4(),
            role_type: role.role_type,
            user_id: role.user_id,
            application_id: role.application_id,
            created_at: Utc::now().naive_utc(),
            updated_at: None,
            db_tenant_id: role.db_tenant_id,
        }
    }
}

impl DbRole {
    pub fn find_by_tenant(pool: &Pool, id: Uuid) -> Result<Vec<Self>, TenetError> {
        let mut connection = database::connection(pool)?;
        let roles = roles::table
            .filter(roles::db_tenant_id.eq(id))
            .load(&mut connection)?;
        Ok(roles)
    }

    pub fn find_by_user(
        pool: &Pool,
        tenant_id: Uuid,
        user_id: Uuid,
    ) -> Result<Vec<Self>, TenetError> {
        let mut connection = database::connection(pool)?;
        let roles = roles::table
            .filter(roles::db_tenant_id.eq(tenant_id))
            .filter(roles::user_id.eq(user_id))
            .load(&mut connection)?;
        Ok(roles)
    }

    pub fn find_by_application(
        pool: &Pool,
        tenant_id: Uuid,
        application_id: Uuid,
    ) -> Result<Vec<Self>, TenetError> {
        let mut connection = database::connection(pool)?;
        let roles = roles::table
            .filter(roles::db_tenant_id.eq(tenant_id))
            .filter(roles::application_id.eq(application_id))
            .load(&mut connection)?;
        Ok(roles)
    }

    pub fn find(pool: &Pool, tenant_id: uuid::Uuid, id: Uuid) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool)?;
        let role = roles::table
            .filter(roles::id.eq(id))
            .filter(roles::db_tenant_id.eq(tenant_id))
            .first(&mut connection)?;
        Ok(role)
    }

    pub fn create(pool: &Pool, role: DbRoleMessage) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool)?;

        let new_role = DbRole::from(role);

        let db_role = diesel::insert_into(roles::table)
            .values(new_role)
            .get_result(&mut connection)?;
        Ok(db_role)
    }

    /// Updates a record of the given tenant. The record cannot be moved to another tenant.
    #[allow(dead_code)] // no public update API yet, see issue #23
    pub fn update(
        pool: &Pool,
        tenant_id: Uuid,
        id: Uuid,
        mut role: DbRoleMessage,
    ) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool)?;
        role.db_tenant_id = tenant_id;

        diesel::update(roles::table)
            .filter(roles::id.eq(id))
            .filter(roles::db_tenant_id.eq(tenant_id))
            .set(role)
            .get_result(&mut connection)
            .optional()?
            .ok_or(TenetError::NotFoundError)
    }

    /// Deletes a record of the given tenant.
    pub fn delete(pool: &Pool, tenant_id: Uuid, id: Uuid) -> Result<(), TenetError> {
        let mut connection = database::connection(pool)?;

        let affected = diesel::delete(
            roles::table
                .filter(roles::id.eq(id))
                .filter(roles::db_tenant_id.eq(tenant_id)),
        )
        .execute(&mut connection)?;
        require_affected(affected)
    }
}
