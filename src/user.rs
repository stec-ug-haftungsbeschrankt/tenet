use std::str::FromStr;

use chrono::NaiveDateTime;

use crate::{TenetError, encryption_modes::EncryptionModes, postgresql::dbuser::DbUser};

/// A stored user, as returned by [`crate::Tenant`].
///
/// Contains neither the password nor its hash, so it can safely be serialized
/// or logged. Passwords are checked with [`crate::Tenant::authenticate_user`].
#[derive(Debug, Clone, serde_derive::Serialize, serde_derive::Deserialize)]
pub struct User {
    pub id: uuid::Uuid,
    pub username: String,
    pub encryption_mode: EncryptionModes,
    pub email: String,
    pub email_verified: bool,
    pub full_name: String,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
    pub db_tenant_id: Option<uuid::Uuid>,
}

impl TryFrom<&DbUser> for User {
    type Error = TenetError;

    fn try_from(value: &DbUser) -> Result<Self, TenetError> {
        let encryption_mode = EncryptionModes::from_str(&value.encryption_mode).map_err(|_| {
            TenetError::InvalidData(format!(
                "unknown encryption_mode {:?}",
                value.encryption_mode
            ))
        })?;
        Ok(User {
            id: value.id,
            username: value.email.clone(), // We do not have a concept of username at the moment, we just use email
            encryption_mode,
            email: value.email.clone(),
            email_verified: value.email_verified,
            full_name: value.full_name.clone(),
            created_at: value.created_at,
            updated_at: value.updated_at,
            db_tenant_id: value.db_tenant_id,
        })
    }
}

/// Input for [`crate::Tenant::add_user`].
///
/// Holds the plaintext password, so it can be deserialized from a request but
/// is never serialized, and its `Debug` output redacts the password.
#[derive(Clone, serde_derive::Deserialize)]
pub struct NewUser {
    pub email: String,
    pub full_name: String,
    /// Plaintext password; only its Argon2 hash is stored.
    pub password: String,
    pub encryption_mode: EncryptionModes,
    pub email_verified: bool,
}

impl NewUser {
    /// Creates a new, not yet verified user with Argon2 password hashing.
    pub fn new(
        email: impl Into<String>,
        full_name: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        NewUser {
            email: email.into(),
            full_name: full_name.into(),
            password: password.into(),
            encryption_mode: EncryptionModes::Argon2,
            email_verified: false,
        }
    }
}

impl std::fmt::Debug for NewUser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewUser")
            .field("email", &self.email)
            .field("full_name", &self.full_name)
            .field("password", &"<redacted>")
            .field("encryption_mode", &self.encryption_mode)
            .field("email_verified", &self.email_verified)
            .finish()
    }
}
