//! Random tokens. Only their hashes are stored.

use chrono::{NaiveDateTime, TimeDelta, Utc};
use rand::RngExt;
use sha2::{Digest, Sha256};

use crate::TenetError;

/// Returns 256 random bits, written in hexadecimal.
pub(crate) fn generate() -> String {
    let bytes: [u8; 32] = rand::rng().random();
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What is stored of a token. A fast hash suffices: tokens cannot be guessed.
pub(crate) fn hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// The point in time `lifetime` from now.
pub(crate) fn expiry(lifetime: std::time::Duration) -> Result<NaiveDateTime, TenetError> {
    TimeDelta::from_std(lifetime)
        .ok()
        .and_then(|delta| Utc::now().naive_utc().checked_add_signed(delta))
        // PostgreSQL ends long before chrono does.
        .filter(|at| chrono::Datelike::year(at) < 200_000)
        .ok_or_else(|| TenetError::Validation("lifetime is too long".to_string()))
}
