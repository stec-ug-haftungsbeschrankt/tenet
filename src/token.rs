//! Random tokens. Only their hashes are stored.

use jiff::{SignedDuration, civil::DateTime};
use rand::RngExt;
use sha2::{Digest, Sha256};

use crate::{TenetError, time::utc_now};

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
pub(crate) fn expiry(lifetime: std::time::Duration) -> Result<DateTime, TenetError> {
    SignedDuration::try_from(lifetime)
        .ok()
        // Fails beyond the year 9999, where jiff ends.
        .and_then(|duration| utc_now().checked_add(duration).ok())
        .ok_or_else(|| TenetError::Validation("lifetime is too long".to_string()))
}
