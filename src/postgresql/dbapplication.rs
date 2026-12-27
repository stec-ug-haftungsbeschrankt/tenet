use chrono::{NaiveDateTime, Utc};
use uuid::Uuid;
use serde::{Serialize, Deserialize};
use diesel::{
    self,
    Queryable,
    Insertable,
};
use diesel::prelude::*;

use super::{database, require_affected};
use super::database::Pool;
use super::dbtenant::DbTenant;
use crate::TenetError;
use crate::schema::applications;


#[derive(Debug, Serialize, Deserialize, PartialEq, AsChangeset)]
#[diesel(belongs_to(DbTenant))]
#[diesel(table_name = applications)]
pub struct DbApplicationMessage {
    pub application_type: String,
    pub storage_id: Option<uuid::Uuid>,
    pub db_tenant_id: Option<uuid::Uuid>
}



#[derive(Debug, Serialize, Deserialize, Identifiable, Associations, PartialEq, Queryable, Insertable)]
#[diesel(belongs_to(DbTenant))]
#[diesel(table_name = applications)]
pub struct DbApplication {
    pub id: uuid::Uuid,
    pub application_type: String,
    pub storage_id: Option<uuid::Uuid>,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
    pub db_tenant_id: Option<uuid::Uuid>
}


impl From<DbApplicationMessage> for DbApplication {
    fn from(application: DbApplicationMessage) -> Self {
        DbApplication {
            id: Uuid::new_v4(),
            application_type: application.application_type,
            storage_id: application.storage_id,
            created_at: Utc::now().naive_utc(),
            updated_at: None,
            db_tenant_id: application.db_tenant_id
        }
    }
}


impl DbApplication {
    pub fn find_all(pool: &Pool) -> Result<Vec<Self>, TenetError> {
        let mut connection = database::connection(pool)?;
        let applications = applications::table.load::<DbApplication>(&mut connection)?;
        Ok(applications)
    }

    pub fn find_by_tenant(pool: &Pool, id: Uuid) -> Result<Vec<Self>, TenetError> {
        let mut connection = database::connection(pool)?;
        let applications = applications::table.filter(applications::db_tenant_id.eq(id)).load(&mut connection)?;
        Ok(applications)
    }

    pub fn find(pool: &Pool, tenant_id: uuid::Uuid, application_id: Uuid) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool)?;
        let application = applications::table
            .filter(applications::id.eq(application_id))
            .filter(applications::db_tenant_id.eq(tenant_id))
            .first(&mut connection)?;
        Ok(application)
    }

    pub fn create(pool: &Pool, application: DbApplicationMessage) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool)?;

        let new_application = DbApplication::from(application);

        let db_application = diesel::insert_into(applications::table)
            .values(new_application)
            .get_result(&mut connection)?;
        Ok(db_application)
    }

    /// Updates a record of the given tenant. The record cannot be moved to another tenant.
    #[allow(dead_code)] // no public update API yet, see issue #23
    pub fn update(pool: &Pool, tenant_id: Uuid, id: Uuid, mut application: DbApplicationMessage) -> Result<Self, TenetError> {
        let mut connection = database::connection(pool)?;
        application.db_tenant_id = Some(tenant_id);

        diesel::update(applications::table)
            .filter(applications::id.eq(id))
            .filter(applications::db_tenant_id.eq(tenant_id))
            .set(application)
            .get_result(&mut connection)
            .optional()?
            .ok_or(TenetError::NotFoundError)
    }

    /// Deletes a record of the given tenant.
    pub fn delete(pool: &Pool, tenant_id: Uuid, id: Uuid) -> Result<(), TenetError> {
        let mut connection = database::connection(pool)?;

        let affected = diesel::delete(
            applications::table
                .filter(applications::id.eq(id))
                .filter(applications::db_tenant_id.eq(tenant_id))
            )
            .execute(&mut connection)?;
        require_affected(affected)
    }
}
