//! Validation and normalisation of user input.

use crate::TenetError;

/// Shortest accepted password, in characters.
pub const MIN_PASSWORD_LENGTH: usize = 8;
/// Longest accepted password, in bytes. Bounds the cost of hashing.
pub const MAX_PASSWORD_LENGTH: usize = 128;

fn invalid<T>(message: &str) -> Result<T, TenetError> {
    Err(TenetError::Validation(message.to_string()))
}

/// The form in which e-mail addresses are stored and looked up.
pub(crate) fn normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}

/// Returns the normalised address. This is a plausibility check only; whether
/// an address exists is established by verifying it.
pub(crate) fn email(email: &str) -> Result<String, TenetError> {
    let email = normalize_email(email);
    let plausible = email.len() <= 254
        && !email.chars().any(|c| c.is_whitespace() || c.is_control())
        && matches!(
            email.split_once('@'),
            Some((local, domain))
                if !local.is_empty() && !domain.is_empty() && !domain.contains('@')
        );
    if !plausible {
        return invalid("e-mail address is not valid");
    }
    Ok(email)
}

pub(crate) fn password(password: &str) -> Result<(), TenetError> {
    if password.chars().count() < MIN_PASSWORD_LENGTH {
        return invalid("password must have at least 8 characters");
    }
    if password.len() > MAX_PASSWORD_LENGTH {
        return invalid("password must not be longer than 128 bytes");
    }
    Ok(())
}

/// Returns the value without surrounding white space; `what` names it in errors.
pub(crate) fn not_blank(what: &str, value: &str) -> Result<String, TenetError> {
    match value.trim() {
        "" => invalid(&format!("{what} must not be empty")),
        trimmed => Ok(trimmed.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_email() {
        assert_eq!("a@x.de", email("  A@X.de ").unwrap());
    }

    #[test]
    fn rejects_implausible_email() {
        for value in ["", "a", "@x.de", "a@", "a@b@c", "a b@x.de"] {
            assert!(email(value).is_err(), "{value:?}");
        }
        assert!(email(&format!("{}@x.de", "a".repeat(250))).is_err());
    }

    #[test]
    fn limits_password_length() {
        assert!(password("1234567").is_err());
        assert!(password("12345678").is_ok());
        assert!(password(&"a".repeat(128)).is_ok());
        assert!(password(&"a".repeat(129)).is_err());
    }

    #[test]
    fn rejects_blank_values() {
        assert!(not_blank("title", "  ").is_err());
        assert_eq!("a", not_blank("title", " a ").unwrap());
    }
}
