use std::{fmt::Display, str::FromStr};

#[derive(
    Debug, Clone, serde_derive::Serialize, serde_derive::Deserialize, PartialEq, PartialOrd,
)]
/// The algorithms passwords are hashed with.
pub enum PasswordHashAlgorithm {
    /// Argon2id. Stored hashes record their own parameters.
    Argon2,
}

impl FromStr for PasswordHashAlgorithm {
    type Err = ();

    fn from_str(input: &str) -> Result<PasswordHashAlgorithm, Self::Err> {
        match input {
            "Argon2" => Ok(PasswordHashAlgorithm::Argon2),
            _ => Err(()),
        }
    }
}

impl Display for PasswordHashAlgorithm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self)
    }
}
