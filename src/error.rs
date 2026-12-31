use thiserror::Error;

/// Represents the various error types that can occur in the Tenet system.
///
/// This enum collects all possible error types and implements the `Error` trait
/// for better error handling and error messages.
#[derive(Error, Debug)]
pub enum TenetError {
    /// Error accessing data storage
    #[error("Data storage access failed")]
    IoError(#[from] std::io::Error),
    
    /// Error during data serialization or deserialization
    #[error("Serialization or Deserialization failed")]
    SerializationError(#[from] serde_json::Error),
    
    /// Error connecting to the database
    #[error("Database Connection Error")]
    DatabaseConnectionError(#[from] r2d2::Error),
    
    /// General database error
    #[error("Database Error")]
    DatabaseError(#[source] diesel::result::Error),
    
    /// Error hashing passwords
    #[error("Password hashing Error")]
    PasswordHashingError(#[from] argon2::Error),
    
    /// Running the embedded database migrations failed
    #[error("Database migration failed: {0}")]
    MigrationError(String),

    /// The requested resource was not found
    #[error("Not found")]
    NotFoundError,

    /// The database contains a value this version does not understand
    #[error("Invalid data in database: {0}")]
    InvalidData(String),
}

impl From<diesel::result::Error> for TenetError {
    fn from(error: diesel::result::Error) -> Self {
        match error {
            diesel::result::Error::NotFound => TenetError::NotFoundError,
            other => TenetError::DatabaseError(other),
        }
    }
}

/// Parses a text column into one of the public enums.
pub(crate) fn parse_column<T: std::str::FromStr>(column: &str, value: &str) -> Result<T, TenetError> {
    value
        .parse()
        .map_err(|_| TenetError::InvalidData(format!("unknown {column} '{value}'")))
}


