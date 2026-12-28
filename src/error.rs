use diesel::result::{DatabaseErrorKind, Error as DieselError};
use thiserror::Error;

/// Represents the various error types that can occur in the Tenet system.
///
/// This enum collects all possible error types and implements the `Error` trait
/// for better error handling and error messages. New variants may be added.
#[derive(Error, Debug)]
#[non_exhaustive]
pub enum TenetError {
    /// Error accessing data storage
    #[error("Data storage access failed: {0}")]
    IoError(#[from] std::io::Error),

    /// Error during data serialization or deserialization
    #[error("Serialization or deserialization failed: {0}")]
    SerializationError(#[from] serde_json::Error),

    /// Error connecting to the database
    #[error("Database connection error: {0}")]
    DatabaseConnectionError(String),

    /// General database error
    #[error("Database error: {0}")]
    DatabaseError(#[source] DieselError),

    /// Error hashing passwords
    #[error("Password hashing error: {0}")]
    PasswordHashingError(#[from] argon2::Error),

    /// Running the embedded database migrations failed
    #[error("Database migration failed: {0}")]
    MigrationError(String),

    /// The requested resource was not found
    #[error("Not found")]
    NotFoundError,

    /// A unique constraint was violated; holds the name of the constraint
    #[error("Already exists: {0}")]
    AlreadyExists(String),

    /// The value is not connected to a database
    #[error("Not connected to a database")]
    NotConnected,

    /// A connection string was to be written or read without an encryption key
    #[error("An encryption key is required for storage connection strings")]
    EncryptionKeyRequired,

    /// A stored secret could not be encrypted or decrypted, e.g. wrong key
    #[error("Encryption or decryption failed")]
    EncryptionError,

    /// A passkey operation without a relying party, see `TenetBuilder::webauthn`
    #[error("WebAuthn is not configured")]
    WebauthnNotConfigured,

    /// The browser's WebAuthn answer was not acceptable
    #[error("WebAuthn failed: {0}")]
    Webauthn(String),

    /// The given current password is wrong
    #[error("Invalid credentials")]
    InvalidCredentials,

    /// The input was rejected
    #[error("Invalid input: {0}")]
    Validation(String),

    /// The record cannot be deleted because other records still use it
    #[error("Still in use")]
    InUse,

    /// The database holds a value this version of the library cannot read
    #[error("Invalid data in database: {0}")]
    InvalidData(String),
}

impl From<DieselError> for TenetError {
    fn from(error: DieselError) -> Self {
        match error {
            DieselError::NotFound => TenetError::NotFoundError,
            DieselError::DatabaseError(DatabaseErrorKind::UniqueViolation, info) => {
                TenetError::AlreadyExists(info.constraint_name().unwrap_or("unknown").to_string())
            }
            other => TenetError::DatabaseError(other),
        }
    }
}
