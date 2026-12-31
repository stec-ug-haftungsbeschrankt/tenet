use crate::time::utc_now;
use jiff::civil::DateTime;
use std::str::FromStr;

use crate::{TenetError, postgresql::dbrole::DbRole, role_type::RoleType};

#[derive(Debug, Clone, Copy, serde_derive::Serialize, serde_derive::Deserialize)]
/// The role a user has for one application.
pub struct Role {
    /// Identifier, assigned when the record is stored.
    pub id: uuid::Uuid,
    /// The permission level.
    pub role_type: RoleType,
    /// The user.
    pub user_id: uuid::Uuid,
    /// The application.
    pub application_id: uuid::Uuid,
    /// When the record was created (UTC).
    #[serde(serialize_with = "crate::time::serialize")]
    pub created_at: DateTime,
    /// When the record last changed (UTC).
    #[serde(serialize_with = "crate::time::serialize_option")]
    pub updated_at: Option<DateTime>,
    /// The tenant the record belongs to.
    pub db_tenant_id: uuid::Uuid,
}

impl TryFrom<&DbRole> for Role {
    type Error = TenetError;

    fn try_from(value: &DbRole) -> Result<Self, TenetError> {
        let role_type = RoleType::from_str(&value.role_type).map_err(|_| {
            TenetError::InvalidData(format!("unknown role_type {:?}", value.role_type))
        })?;
        Ok(Role {
            id: value.id,
            role_type,
            user_id: value.user_id,
            application_id: value.application_id,
            created_at: value.created_at,
            updated_at: value.updated_at,
            db_tenant_id: value.db_tenant_id,
        })
    }
}

impl Role {
    /// A role to pass to [`crate::Tenant::add_role`].
    pub fn new(
        role_type: RoleType,
        user_id: uuid::Uuid,
        application_id: uuid::Uuid,
        tenant_id: uuid::Uuid,
    ) -> Self {
        Role {
            id: uuid::Uuid::new_v4(),
            user_id,
            application_id,
            role_type,
            created_at: utc_now(),
            updated_at: None,
            db_tenant_id: tenant_id,
        }
    }
}
