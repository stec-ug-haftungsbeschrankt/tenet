//! The second factor: time-based one-time passwords, passkeys and recovery codes.

use jiff::civil::DateTime;
use std::time::Duration;

use rand::RngExt;
use totp_rs::{Builder, Secret, Totp};
use uuid::Uuid;

use crate::{
    Tenant, TenetError, User,
    encryption::EncryptionKey,
    postgresql::{
        dbpasskey,
        dbtoken::{self, Purpose},
        dbtotp,
        dbuser::DbUser,
    },
    token,
};

/// How long the second factor may take after the password.
const CHALLENGE_LIFETIME: Duration = Duration::from_secs(5 * 60);
const RECOVERY_CODES: usize = 10;

/// The outcome of [`Tenant::authenticate_user`].
#[derive(Clone)]
pub enum Authentication {
    /// Unknown user, wrong password, or a locked or disabled account.
    Rejected,
    /// The password is right and no second factor is set up.
    Authenticated(User),
    /// The password is right, but the user is not logged in yet: pass
    /// `challenge` and a code to [`Tenant::complete_second_factor`], or use a
    /// passkey (feature `webauthn`).
    SecondFactorRequired {
        /// Who is logging in.
        user_id: Uuid,
        /// Proves that the password was right; single-use and short-lived.
        challenge: String,
    },
}

impl Authentication {
    /// The user, only if nothing more is needed to log in.
    pub fn into_user(self) -> Option<User> {
        match self {
            Authentication::Authenticated(user) => Some(user),
            _ => None,
        }
    }
}

impl std::fmt::Debug for Authentication {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Authentication::Rejected => f.write_str("Rejected"),
            Authentication::Authenticated(user) => {
                f.debug_tuple("Authenticated").field(user).finish()
            }
            Authentication::SecondFactorRequired { user_id, .. } => f
                .debug_struct("SecondFactorRequired")
                .field("user_id", user_id)
                .finish_non_exhaustive(),
        }
    }
}

/// What the user needs to set up an authenticator app. Show it once.
#[derive(Clone, serde_derive::Serialize)]
pub struct TotpEnrollment {
    /// The shared secret in Base32, for typing it in.
    pub secret: String,
    /// An `otpauth://` address, usually shown as a QR code.
    pub url: String,
}

impl std::fmt::Debug for TotpEnrollment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TotpEnrollment(<redacted>)")
    }
}

/// A registered passkey or security key.
#[derive(Debug, Clone, serde_derive::Serialize)]
pub struct PasskeyInfo {
    /// Identifier, assigned when the record is stored.
    pub id: Uuid,
    /// The name the user gave the key.
    pub name: String,
    /// When the record was created (UTC).
    #[serde(serialize_with = "crate::time::serialize")]
    pub created_at: DateTime,
    /// When the key last completed a login (UTC).
    #[serde(serialize_with = "crate::time::serialize_option")]
    pub last_used_at: Option<DateTime>,
}

fn totp(secret: Secret, issuer: Option<&str>, account: &str) -> Result<Totp, TenetError> {
    Builder::new()
        .with_secret(secret)
        .with_issuer(issuer)
        .with_account_name(account)
        .build()
        .map_err(|error| TenetError::Validation(error.to_string()))
}

/// Ties an encrypted secret to its user.
fn context(tenant_id: Uuid, user_id: Uuid) -> Vec<u8> {
    [tenant_id.as_bytes().as_slice(), user_id.as_bytes(), b"totp"].concat()
}

/// The time step of the code, if it is valid now.
fn matching_step(secret: &str, code: &str) -> Result<Option<i64>, TenetError> {
    let secret = Secret::try_from_base32(secret).map_err(|_| TenetError::EncryptionError)?;
    let now = u64::try_from(jiff::Timestamp::now().as_second()).unwrap_or_default();
    Ok(totp(secret, None, "")?
        .check(code.trim(), now)
        .and_then(|step| i64::try_from(step).ok()))
}

impl Tenant {
    fn encryption_key(&self) -> Result<&EncryptionKey, TenetError> {
        self.key.as_ref().ok_or(TenetError::EncryptionKeyRequired)
    }

    /// Whether logging in needs a second factor. Independent of the `webauthn`
    /// feature: a build without it must not let passkey users in by password.
    pub(crate) async fn has_second_factor(&self, user_id: Uuid) -> Result<bool, TenetError> {
        let pool = self.pool()?;
        let enrolled = dbtotp::find(pool, self.id, user_id).await?;
        Ok(enrolled.is_some_and(|totp| totp.confirmed)
            || !dbpasskey::find_by_user(pool, self.id, user_id)
                .await?
                .is_empty())
    }

    /// The user of a valid login challenge, unless locked or disabled.
    pub(crate) async fn challenged_user(
        &self,
        challenge: &str,
    ) -> Result<Option<DbUser>, TenetError> {
        let pool = self.pool()?;
        let hash = token::hash(challenge);
        let user_id = match dbtoken::find(pool, self.id, Purpose::SecondFactor, &hash).await {
            Ok(user_id) => user_id,
            Err(TenetError::NotFoundError) => return Ok(None),
            Err(error) => return Err(error),
        };
        let user = DbUser::find(pool, self.id, user_id).await?;
        Ok((!user.disabled && !user.is_locked()).then_some(user))
    }

    /// The passkeys of a user.
    pub async fn get_passkeys(&self, user_id: Uuid) -> Result<Vec<PasskeyInfo>, TenetError> {
        let rows = dbpasskey::find_by_user(self.pool()?, self.id, user_id).await?;
        Ok(rows
            .into_iter()
            .map(|row| PasskeyInfo {
                id: row.id,
                name: row.name,
                created_at: row.created_at,
                last_used_at: row.last_used_at,
            })
            .collect())
    }

    /// Removes a passkey of a user. Who may do this is up to the application.
    pub async fn delete_passkey(&self, user_id: Uuid, passkey_id: Uuid) -> Result<(), TenetError> {
        dbpasskey::delete(self.pool()?, self.id, user_id, passkey_id).await
    }

    /// Replaces the recovery codes of a user with a second factor. They cannot
    /// be read again. [`Tenant::confirm_totp`] creates the first set; users with
    /// passkeys only get theirs here.
    ///
    /// # Errors
    ///
    /// [`TenetError::NotFoundError`] if the user has no second factor.
    pub async fn regenerate_recovery_codes(
        &self,
        user_id: Uuid,
    ) -> Result<Vec<String>, TenetError> {
        if !self.has_second_factor(user_id).await? {
            return Err(TenetError::NotFoundError);
        }
        let codes: Vec<String> = (0..RECOVERY_CODES)
            .map(|_| {
                let bytes: [u8; 10] = rand::rng().random();
                bytes.iter().map(|byte| format!("{byte:02x}")).collect()
            })
            .collect();
        let hashes: Vec<_> = codes.iter().map(|code| token::hash(code)).collect();
        dbtotp::replace_recovery_codes(self.pool()?, self.id, user_id, &hashes).await?;
        Ok(codes)
    }

    /// Issues the challenge for the second step of a login.
    pub(crate) async fn second_factor_challenge(
        &self,
        user_id: Uuid,
    ) -> Result<String, TenetError> {
        let challenge = token::generate();
        dbtoken::create(
            self.pool()?,
            self.id,
            user_id,
            Purpose::SecondFactor,
            &token::hash(&challenge),
            token::expiry(CHALLENGE_LIFETIME)?,
        )
        .await?;
        Ok(challenge)
    }

    /// Creates a TOTP secret for the user. It has no effect until
    /// [`Tenant::confirm_totp`] shows that the user's app has it.
    ///
    /// Who may enrol is up to the application: ask for the password first.
    ///
    /// # Errors
    ///
    /// [`TenetError::EncryptionKeyRequired`] without an encryption key,
    /// [`TenetError::AlreadyExists`] if TOTP is already active.
    pub async fn start_totp_enrollment(
        &self,
        user_id: Uuid,
        issuer: &str,
    ) -> Result<TotpEnrollment, TenetError> {
        let key = self.encryption_key()?;
        let user = DbUser::find(self.pool()?, self.id, user_id).await?;
        let secret = Secret::generate();
        let base32 = secret.to_base32();
        let url = totp(secret, Some(issuer), &user.email)?
            .to_url()
            .map_err(|error| TenetError::Validation(error.to_string()))?;
        let encrypted = key.encrypt(&base32, &context(self.id, user.id))?;
        dbtotp::enroll(self.pool()?, self.id, user.id, &encrypted).await?;
        Ok(TotpEnrollment {
            secret: base32,
            url,
        })
    }

    /// Activates TOTP with a first code and returns the recovery codes, which
    /// each replace a TOTP code once. Show them now: they cannot be read again.
    /// Ends the user's sessions.
    ///
    /// # Errors
    ///
    /// [`TenetError::InvalidCredentials`] for a wrong code and
    /// [`TenetError::NotFoundError`] if no enrolment was started.
    pub async fn confirm_totp(&self, user_id: Uuid, code: &str) -> Result<Vec<String>, TenetError> {
        let pool = self.pool()?;
        let enrolled = dbtotp::find(pool, self.id, user_id)
            .await?
            .filter(|totp| !totp.confirmed)
            .ok_or(TenetError::NotFoundError)?;
        let secret = self
            .encryption_key()?
            .decrypt(&enrolled.secret, &context(self.id, user_id))?;
        let step = matching_step(&secret, code)?.ok_or(TenetError::InvalidCredentials)?;
        if !dbtotp::use_step(pool, self.id, user_id, step).await? {
            return Err(TenetError::InvalidCredentials);
        }

        let codes = self.regenerate_recovery_codes(user_id).await?;
        self.revoke_user_sessions(user_id).await?;
        Ok(codes)
    }

    /// Finishes a login with a TOTP code or a recovery code. `None` if the
    /// challenge or the code is not accepted; wrong codes count towards the
    /// lockout.
    pub async fn complete_second_factor(
        &self,
        challenge: &str,
        code: &str,
    ) -> Result<Option<User>, TenetError> {
        let pool = self.pool()?;
        let hash = token::hash(challenge);
        let Some(user) = self.challenged_user(challenge).await? else {
            return Ok(None);
        };
        let user_id = user.id;

        let step = match dbtotp::find(pool, self.id, user_id).await? {
            Some(enrolled) if enrolled.confirmed => {
                let secret = self
                    .encryption_key()?
                    .decrypt(&enrolled.secret, &context(self.id, user_id))?;
                matching_step(&secret, code)?
            }
            _ => None,
        };
        let accepted = match step {
            Some(step) => dbtotp::use_step(pool, self.id, user_id, step).await?,
            None => {
                let code = code.trim().to_lowercase();
                dbtotp::use_recovery_code(pool, self.id, user_id, &token::hash(&code)).await?
            }
        };
        if !accepted {
            self.record_failure(&user).await?;
            return Ok(None);
        }

        // The challenge works once, also for concurrent calls.
        match dbtoken::consume(pool, self.id, Purpose::SecondFactor, &hash).await {
            Ok(_) => {}
            Err(TenetError::NotFoundError) => return Ok(None),
            Err(error) => return Err(error),
        }
        DbUser::clear_failures(pool, self.id, user_id).await?;
        User::try_from(&user).map(Some)
    }

    /// Removes TOTP, and the recovery codes if no passkey remains. Who may do
    /// this is up to the application.
    pub async fn disable_totp(&self, user_id: Uuid) -> Result<(), TenetError> {
        let pool = self.pool()?;
        DbUser::find(pool, self.id, user_id).await?;
        let keep_codes = !dbpasskey::find_by_user(pool, self.id, user_id)
            .await?
            .is_empty();
        dbtotp::delete(pool, self.id, user_id, keep_codes).await
    }
}
