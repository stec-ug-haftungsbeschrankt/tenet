//! The account lifecycle: e-mail verification, password reset, disabling,
//! lockout and sessions.

use jiff::civil::DateTime;
use std::time::Duration;

use uuid::Uuid;

use crate::{
    Tenant, TenetError, User,
    postgresql::{
        dbsession::{self, DbSession},
        dbtoken::{self, Purpose},
        dbuser::DbUser,
    },
    token, validation,
};

/// When an account is locked after failed logins.
///
/// Locking limits password guessing, but also lets anyone who knows an address
/// keep its owner out for a while. Rate-limit by source address as well.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockoutPolicy {
    /// Consecutive failures that lock the account.
    pub max_attempts: u32,
    /// How long it stays locked.
    pub duration: Duration,
}

impl Default for LockoutPolicy {
    /// Ten attempts, then 15 minutes.
    fn default() -> Self {
        LockoutPolicy {
            max_attempts: 10,
            duration: Duration::from_secs(15 * 60),
        }
    }
}

/// A login session. The token itself is only returned when it is created.
#[derive(Debug, Clone, serde_derive::Serialize, serde_derive::Deserialize)]
pub struct Session {
    /// Identifier, assigned when the record is stored.
    pub id: Uuid,
    /// The user.
    pub user_id: Uuid,
    /// When the record was created (UTC).
    #[serde(serialize_with = "crate::time::serialize")]
    pub created_at: DateTime,
    /// When the session ends (UTC).
    #[serde(serialize_with = "crate::time::serialize")]
    pub expires_at: DateTime,
}

impl From<DbSession> for Session {
    fn from(value: DbSession) -> Self {
        Session {
            id: value.id,
            user_id: value.user_id,
            created_at: value.created_at,
            expires_at: value.expires_at,
        }
    }
}

impl Tenant {
    /// The user with this e-mail address.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if this tenant has no such user.
    pub async fn get_user_by_email(&self, email: &str) -> Result<User, TenetError> {
        let user =
            DbUser::find_by_tenant_and_email(self.pool()?, self.id, email.to_string()).await?;
        User::try_from(&user)
    }

    /// Creates a token that proves access to the user's mailbox. Send it there
    /// and pass it to [`Tenant::verify_email`]. It works once, and replaces any
    /// earlier one.
    pub async fn create_email_verification_token(
        &self,
        user_id: Uuid,
        lifetime: Duration,
    ) -> Result<String, TenetError> {
        self.create_token(user_id, Purpose::VerifyEmail, lifetime)
            .await
    }

    /// Creates a token for [`Tenant::reset_password_with_token`]. Send it to the
    /// user's address only. It works once, and replaces any earlier one.
    pub async fn create_password_reset_token(
        &self,
        user_id: Uuid,
        lifetime: Duration,
    ) -> Result<String, TenetError> {
        self.create_token(user_id, Purpose::ResetPassword, lifetime)
            .await
    }

    async fn create_token(
        &self,
        user_id: Uuid,
        purpose: Purpose,
        lifetime: Duration,
    ) -> Result<String, TenetError> {
        let pool = self.pool()?;
        let user = DbUser::find(pool, self.id, user_id).await?;
        let token = token::generate();
        let expires_at = token::expiry(lifetime)?;
        dbtoken::create(
            pool,
            self.id,
            user.id,
            purpose,
            &token::hash(&token),
            expires_at,
        )
        .await?;
        Ok(token)
    }

    /// Marks the e-mail address of the token's user as verified.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] for an unknown, expired or used token.
    pub async fn verify_email(&self, token: &str) -> Result<User, TenetError> {
        let pool = self.pool()?;
        let user_id =
            dbtoken::consume(pool, self.id, Purpose::VerifyEmail, &token::hash(token)).await?;
        DbUser::set_verified(pool, self.id, user_id).await?;
        self.get_user_by_id(user_id).await
    }

    /// Sets a new password with a token from
    /// [`Tenant::create_password_reset_token`]. Ends all sessions of the user
    /// and lifts a lockout.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::Validation`] for an unacceptable password, leaving
    /// the token usable, and [`TenetError::NotFoundError`] for an unknown,
    /// expired or used token.
    pub async fn reset_password_with_token(
        &self,
        token: &str,
        new: &str,
    ) -> Result<User, TenetError> {
        validation::password(new)?;
        let pool = self.pool()?;
        let user_id =
            dbtoken::consume(pool, self.id, Purpose::ResetPassword, &token::hash(token)).await?;
        self.reset_password(user_id, new).await?;
        self.get_user_by_id(user_id).await
    }

    /// Disables an account: it cannot log in and its sessions and tokens end.
    pub async fn disable_user(&self, user_id: Uuid) -> Result<(), TenetError> {
        let pool = self.pool()?;
        DbUser::set_disabled(pool, self.id, user_id, true).await?;
        dbsession::delete_for_user(pool, self.id, user_id).await?;
        dbtoken::delete_for_user(pool, user_id).await
    }

    /// Enables a disabled account again.
    pub async fn enable_user(&self, user_id: Uuid) -> Result<(), TenetError> {
        DbUser::set_disabled(self.pool()?, self.id, user_id, false).await
    }

    /// Lifts a lockout and forgets failed attempts.
    pub async fn unlock_user(&self, user_id: Uuid) -> Result<(), TenetError> {
        DbUser::clear_failures(self.pool()?, self.id, user_id).await
    }

    /// Starts a session and returns it with its secret token. Call this only
    /// after the user has been authenticated.
    ///
    /// # Errors
    ///
    /// Returns [`TenetError::NotFoundError`] if this tenant has no such enabled user.
    pub async fn create_session(
        &self,
        user_id: Uuid,
        lifetime: Duration,
    ) -> Result<(Session, String), TenetError> {
        let pool = self.pool()?;
        let user = DbUser::find(pool, self.id, user_id).await?;
        if user.disabled {
            return Err(TenetError::NotFoundError);
        }
        let token = token::generate();
        let expires_at = token::expiry(lifetime)?;
        let session =
            dbsession::create(pool, self.id, user.id, &token::hash(&token), expires_at).await?;
        Ok((session.into(), token))
    }

    /// The user of a session token, or `None` if the token is unknown, expired
    /// or revoked, or the account is disabled.
    pub async fn authenticate_session(&self, token: &str) -> Result<Option<User>, TenetError> {
        let pool = self.pool()?;
        let session = match dbsession::find(pool, self.id, &token::hash(token)).await {
            Ok(session) => session,
            Err(TenetError::NotFoundError) => return Ok(None),
            Err(error) => return Err(error),
        };
        let user = DbUser::find(pool, self.id, session.user_id).await?;
        if user.disabled {
            return Ok(None);
        }
        User::try_from(&user).map(Some)
    }

    /// The unexpired sessions of a user.
    pub async fn get_sessions(&self, user_id: Uuid) -> Result<Vec<Session>, TenetError> {
        let sessions = dbsession::find_by_user(self.pool()?, self.id, user_id).await?;
        Ok(sessions.into_iter().map(Session::from).collect())
    }

    /// Ends one session.
    pub async fn revoke_session(&self, session_id: Uuid) -> Result<(), TenetError> {
        dbsession::delete(self.pool()?, self.id, session_id).await
    }

    /// Ends all sessions of a user.
    pub async fn revoke_user_sessions(&self, user_id: Uuid) -> Result<(), TenetError> {
        dbsession::delete_for_user(self.pool()?, self.id, user_id).await
    }
}
