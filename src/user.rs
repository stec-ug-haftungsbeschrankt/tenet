use jiff::civil::DateTime;
use std::str::FromStr;

use crate::{
    TenetError, password_hash_algorithm::PasswordHashAlgorithm, postgresql::dbuser::DbUser,
};

/// A stored user, as returned by [`crate::Tenant`].
///
/// Contains neither the password nor its hash, so it can safely be serialized
/// or logged. Passwords are checked with [`crate::Tenant::authenticate_user`].
#[derive(Debug, Clone, serde_derive::Serialize, serde_derive::Deserialize)]
pub struct User {
    /// Identifier, assigned when the record is stored.
    pub id: uuid::Uuid,
    /// How the password is hashed.
    pub password_hash_algorithm: PasswordHashAlgorithm,
    /// E-mail address, unique within the tenant.
    pub email: String,
    /// Whether the user has shown that the address is theirs.
    pub email_verified: bool,
    /// The display name.
    pub full_name: String,
    /// When the record was created (UTC).
    #[serde(serialize_with = "crate::time::serialize")]
    pub created_at: DateTime,
    /// When the record last changed (UTC).
    #[serde(serialize_with = "crate::time::serialize_option")]
    pub updated_at: Option<DateTime>,
    /// The tenant the record belongs to.
    pub db_tenant_id: uuid::Uuid,
}

impl TryFrom<&DbUser> for User {
    type Error = TenetError;

    fn try_from(value: &DbUser) -> Result<Self, TenetError> {
        let password_hash_algorithm = PasswordHashAlgorithm::from_str(&value.encryption_mode)
            .map_err(|_| {
                TenetError::InvalidData(format!(
                    "unknown password_hash_algorithm {:?}",
                    value.encryption_mode
                ))
            })?;
        Ok(User {
            id: value.id,
            password_hash_algorithm,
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
    /// E-mail address, unique within the tenant.
    pub email: String,
    /// The display name.
    pub full_name: String,
    /// Plaintext password; only its Argon2 hash is stored.
    pub password: String,
    /// How the password is hashed.
    pub password_hash_algorithm: PasswordHashAlgorithm,
    /// Whether the user has shown that the address is theirs.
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
            password_hash_algorithm: PasswordHashAlgorithm::Argon2,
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
            .field("password_hash_algorithm", &self.password_hash_algorithm)
            .field("email_verified", &self.email_verified)
            .finish()
    }
}
