//! Encryption of secrets stored in the database.

use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use rand::RngExt;

use crate::TenetError;

/// Marks a value written by [`EncryptionKey::encrypt`].
pub(crate) const PREFIX: &str = "enc:v1:";
const NONCE_LENGTH: usize = 24;

/// The 256 bit key that protects storage connection strings.
///
/// Create it from 32 random bytes and keep it outside the database, for example
/// in a secret manager. Without it the stored connection strings are lost.
///
/// ```
/// use stec_tenet::EncryptionKey;
///
/// let key = EncryptionKey::from_hex(&"ab".repeat(32)).unwrap();
/// assert_eq!("EncryptionKey(<redacted>)", format!("{key:?}"));
/// ```
#[derive(Clone)]
pub struct EncryptionKey([u8; 32]);

impl std::fmt::Debug for EncryptionKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EncryptionKey(<redacted>)")
    }
}

impl EncryptionKey {
    /// Uses the given bytes as key.
    pub fn new(bytes: [u8; 32]) -> Self {
        EncryptionKey(bytes)
    }

    /// Reads a key written as 64 hexadecimal digits.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::Validation`] for any other input.
    pub fn from_hex(hex: &str) -> Result<Self, TenetError> {
        decode_hex(hex.trim())
            .and_then(|bytes| bytes.try_into().ok())
            .map(EncryptionKey)
            .ok_or_else(|| {
                TenetError::Validation("encryption key must be 64 hex digits".to_string())
            })
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new(&self.0.into())
    }

    /// Encrypts `plaintext`. The result can only be decrypted with the same
    /// `context`, so it cannot be moved to another record.
    pub(crate) fn encrypt(&self, plaintext: &str, context: &[u8]) -> Result<String, TenetError> {
        let nonce: [u8; NONCE_LENGTH] = rand::rng().random();
        let payload = Payload {
            msg: plaintext.as_bytes(),
            aad: context,
        };
        let ciphertext = self
            .cipher()
            .encrypt(&XNonce::from(nonce), payload)
            .map_err(|_| TenetError::EncryptionError)?;
        Ok(format!(
            "{PREFIX}{}{}",
            encode_hex(&nonce),
            encode_hex(&ciphertext)
        ))
    }

    pub(crate) fn decrypt(&self, value: &str, context: &[u8]) -> Result<String, TenetError> {
        let bytes = value
            .strip_prefix(PREFIX)
            .and_then(decode_hex)
            .ok_or(TenetError::EncryptionError)?;
        let (nonce, ciphertext) = bytes
            .split_at_checked(NONCE_LENGTH)
            .ok_or(TenetError::EncryptionError)?;
        let nonce: [u8; NONCE_LENGTH] =
            nonce.try_into().map_err(|_| TenetError::EncryptionError)?;
        let payload = Payload {
            msg: ciphertext,
            aad: context,
        };
        let plaintext = self
            .cipher()
            .decrypt(&XNonce::from(nonce), payload)
            .map_err(|_| TenetError::EncryptionError)?;
        String::from_utf8(plaintext).map_err(|_| TenetError::EncryptionError)
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decrypts_only_with_same_key_and_context() {
        let key = EncryptionKey::new([1; 32]);
        let encrypted = key.encrypt("secret", b"row 1").unwrap();

        assert!(encrypted.starts_with(PREFIX) && !encrypted.contains("secret"));
        assert_ne!(encrypted, key.encrypt("secret", b"row 1").unwrap());
        assert_eq!("secret", key.decrypt(&encrypted, b"row 1").unwrap());
        assert!(key.decrypt(&encrypted, b"row 2").is_err());
        assert!(
            EncryptionKey::new([2; 32])
                .decrypt(&encrypted, b"row 1")
                .is_err()
        );
        assert!(key.decrypt("secret", b"row 1").is_err());
        assert!(key.decrypt("enc:v1:00", b"row 1").is_err());
    }

    #[test]
    fn rejects_malformed_hex_keys() {
        for hex in ["", "ab", &"g".repeat(64), &"ab".repeat(33), &"ä".repeat(32)] {
            assert!(EncryptionKey::from_hex(hex).is_err(), "{hex:?}");
        }
    }
}
