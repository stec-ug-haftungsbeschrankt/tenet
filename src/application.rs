use crate::time::utc_now;
use jiff::civil::DateTime;
use std::str::FromStr;

use crate::{
    TenetError, application_type::ApplicationType, postgresql::dbapplication::DbApplication,
};

#[derive(Debug, Clone, serde_derive::Serialize, serde_derive::Deserialize)]
/// An application of a tenant.
pub struct Application {
    /// Identifier, assigned when the record is stored.
    pub id: uuid::Uuid,
    /// The kind of application.
    pub application_type: ApplicationType,
    /// The storage of the application's data, if any.
    pub storage_id: Option<uuid::Uuid>,
    /// When the record was created (UTC).
    #[serde(serialize_with = "crate::time::serialize")]
    pub created_at: DateTime,
    /// When the record last changed (UTC).
    #[serde(serialize_with = "crate::time::serialize_option")]
    pub updated_at: Option<DateTime>,
    /// The tenant the record belongs to.
    pub db_tenant_id: uuid::Uuid,
}

impl TryFrom<&DbApplication> for Application {
    type Error = TenetError;

    fn try_from(value: &DbApplication) -> Result<Self, TenetError> {
        let application_type =
            ApplicationType::from_str(&value.application_type).map_err(|_| {
                TenetError::InvalidData(format!(
                    "unknown application_type {:?}",
                    value.application_type
                ))
            })?;
        Ok(Application {
            id: value.id,
            application_type,
            storage_id: value.storage_id,
            created_at: value.created_at,
            updated_at: value.updated_at,
            db_tenant_id: value.db_tenant_id,
        })
    }
}

impl Application {
    /// An application to pass to [`crate::Tenant::add_application`].
    pub fn new(
        application_type: ApplicationType,
        storage_id: uuid::Uuid,
        tenant_id: uuid::Uuid,
    ) -> Self {
        Application {
            id: uuid::Uuid::new_v4(),
            application_type,
            storage_id: Some(storage_id),
            created_at: utc_now(),
            updated_at: None,
            db_tenant_id: tenant_id,
        }
    }
}
