//! Passkeys and security keys (WebAuthn) as a second factor.

use crate::time::utc_now;
use jiff_diesel::ToDiesel;
use std::{sync::Arc, time::Duration};

use diesel::prelude::*;
use diesel_async::RunQueryDsl;
use serde::{Serialize, de::DeserializeOwned};
use uuid::Uuid;
use webauthn_rs::{
    Webauthn,
    prelude::{
        CreationChallengeResponse, Passkey, PublicKeyCredential, RegisterPublicKeyCredential,
        RequestChallengeResponse,
    },
};

use crate::{
    PasskeyInfo, Tenant, TenetError, User,
    postgresql::{
        database,
        dbpasskey::{self, DbPasskey},
        dbtoken::{self, Purpose},
        dbuser::DbUser,
    },
    schema::{passkeys, webauthn_states},
    token, validation,
};

/// How long the user has to use the key.
const CEREMONY_LIFETIME: Duration = Duration::from_secs(5 * 60);

fn failed(error: impl std::fmt::Display) -> TenetError {
    TenetError::Webauthn(error.to_string())
}

fn credential(row: &DbPasskey) -> Result<Passkey, TenetError> {
    serde_json::from_str(&row.credential).map_err(|e| TenetError::InvalidData(e.to_string()))
}

impl Tenant {
    /// Uses another relying party than the `Tenet`, for tenants with their own
    /// domain.
    pub fn with_webauthn(mut self, webauthn: Arc<Webauthn>) -> Self {
        self.webauthn = Some(webauthn);
        self
    }

    fn webauthn(&self) -> Result<&Webauthn, TenetError> {
        self.webauthn
            .as_deref()
            .ok_or(TenetError::WebauthnNotConfigured)
    }

    async fn save_state<T: Serialize>(
        &self,
        user_id: Uuid,
        token_hash: &[u8],
        state: &T,
    ) -> Result<(), TenetError> {
        let state = serde_json::to_string(state)?;
        let expires_at = token::expiry(CEREMONY_LIFETIME)?;
        let mut connection = database::connection(self.pool()?).await?;
        diesel::insert_into(webauthn_states::table)
            .values((
                webauthn_states::user_id.eq(user_id),
                webauthn_states::db_tenant_id.eq(self.id),
                webauthn_states::token_hash.eq(token_hash),
                webauthn_states::state.eq(&state),
                webauthn_states::expires_at.eq(expires_at.to_diesel()),
            ))
            .on_conflict((webauthn_states::user_id, webauthn_states::token_hash))
            .do_update()
            .set((
                webauthn_states::state.eq(&state),
                webauthn_states::expires_at.eq(expires_at.to_diesel()),
            ))
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    /// Removes and returns a started ceremony: each can be finished once.
    async fn take_state<T: DeserializeOwned>(
        &self,
        user_id: Uuid,
        token_hash: &[u8],
    ) -> Result<T, TenetError> {
        let mut connection = database::connection(self.pool()?).await?;
        let (state, expires_at): (String, jiff_diesel::DateTime) = diesel::delete(
            webauthn_states::table
                .filter(webauthn_states::user_id.eq(user_id))
                .filter(webauthn_states::db_tenant_id.eq(self.id))
                .filter(webauthn_states::token_hash.eq(token_hash)),
        )
        .returning((webauthn_states::state, webauthn_states::expires_at))
        .get_result(&mut *connection)
        .await?;
        if expires_at.to_jiff() <= utc_now() {
            return Err(TenetError::NotFoundError);
        }
        Ok(serde_json::from_str(&state)?)
    }

    /// Starts registering a passkey. Pass the result to
    /// `navigator.credentials.create()` in the browser.
    ///
    /// Who may register a key is up to the application: ask for the password
    /// first.
    pub async fn start_passkey_registration(
        &self,
        user_id: Uuid,
    ) -> Result<CreationChallengeResponse, TenetError> {
        let pool = self.pool()?;
        let user = DbUser::find(pool, self.id, user_id).await?;
        let existing = dbpasskey::find_by_user(pool, self.id, user_id)
            .await?
            .iter()
            .map(|row| credential(row).map(|key| key.cred_id().clone()))
            .collect::<Result<Vec<_>, _>>()?;
        let (challenge, state) = self
            .webauthn()?
            .start_passkey_registration(user.id, &user.email, &user.full_name, Some(existing))
            .map_err(failed)?;
        self.save_state(user.id, &[], &state).await?;
        Ok(challenge)
    }

    /// Stores the key the browser answered with. From now on logging in needs a
    /// second factor. Ends the user's sessions.
    ///
    /// # Errors
    ///
    /// [`TenetError::NotFoundError`] if no registration is pending,
    /// [`TenetError::Webauthn`] if the answer is not acceptable and
    /// [`TenetError::AlreadyExists`] if the key is registered already.
    pub async fn finish_passkey_registration(
        &self,
        user_id: Uuid,
        name: &str,
        response: &RegisterPublicKeyCredential,
    ) -> Result<PasskeyInfo, TenetError> {
        let name = validation::not_blank("name", name)?;
        let state = self.take_state(user_id, &[]).await?;
        let key = self
            .webauthn()?
            .finish_passkey_registration(response, &state)
            .map_err(failed)?;
        let info = PasskeyInfo {
            id: Uuid::new_v4(),
            name,
            created_at: utc_now(),
            last_used_at: None,
        };
        let mut connection = database::connection(self.pool()?).await?;
        diesel::insert_into(passkeys::table)
            .values((
                passkeys::id.eq(info.id),
                passkeys::user_id.eq(user_id),
                passkeys::db_tenant_id.eq(self.id),
                passkeys::name.eq(&info.name),
                passkeys::credential_id.eq(AsRef::<[u8]>::as_ref(key.cred_id())),
                passkeys::credential.eq(serde_json::to_string(&key)?),
                passkeys::created_at.eq(info.created_at.to_diesel()),
            ))
            .execute(&mut *connection)
            .await?;
        drop(connection);
        self.revoke_user_sessions(user_id).await?;
        Ok(info)
    }

    /// The second step of a login with a passkey: pass the `challenge` of
    /// [`crate::Authentication::SecondFactorRequired`] and give the result to
    /// `navigator.credentials.get()`. `None` if the challenge is not valid or
    /// the user has no passkey.
    pub async fn start_passkey_authentication(
        &self,
        challenge: &str,
    ) -> Result<Option<RequestChallengeResponse>, TenetError> {
        let Some(user) = self.challenged_user(challenge).await? else {
            return Ok(None);
        };
        let keys = dbpasskey::find_by_user(self.pool()?, self.id, user.id)
            .await?
            .iter()
            .map(credential)
            .collect::<Result<Vec<_>, _>>()?;
        if keys.is_empty() {
            return Ok(None);
        }
        let (request, state) = self
            .webauthn()?
            .start_passkey_authentication(&keys)
            .map_err(failed)?;
        self.save_state(user.id, &token::hash(challenge), &state)
            .await?;
        Ok(Some(request))
    }

    /// Finishes a login with the browser's answer. `None` if it is not accepted;
    /// that counts towards the lockout.
    pub async fn finish_passkey_authentication(
        &self,
        challenge: &str,
        response: &PublicKeyCredential,
    ) -> Result<Option<User>, TenetError> {
        let Some(user) = self.challenged_user(challenge).await? else {
            return Ok(None);
        };
        let hash = token::hash(challenge);
        let state = match self.take_state(user.id, &hash).await {
            Ok(state) => state,
            Err(TenetError::NotFoundError) => return Ok(None),
            Err(error) => return Err(error),
        };
        let Ok(result) = self
            .webauthn()?
            .finish_passkey_authentication(response, &state)
        else {
            self.record_failure(&user).await?;
            return Ok(None);
        };

        let pool = self.pool()?;
        // The key may have been removed since the ceremony started.
        let mut used = None;
        for row in dbpasskey::find_by_user(pool, self.id, user.id).await? {
            let mut key = credential(&row)?;
            if key.cred_id() == result.cred_id() {
                key.update_credential(&result);
                used = Some((row.id, serde_json::to_string(&key)?));
            }
        }
        let Some((id, updated)) = used else {
            return Ok(None);
        };
        match dbtoken::consume(pool, self.id, Purpose::SecondFactor, &hash).await {
            Ok(_) => {}
            Err(TenetError::NotFoundError) => return Ok(None),
            Err(error) => return Err(error),
        }
        let mut connection = database::connection(pool).await?;
        diesel::update(passkeys::table)
            .filter(passkeys::id.eq(id))
            .set((
                passkeys::credential.eq(updated),
                passkeys::last_used_at.eq(utc_now().to_diesel()),
            ))
            .execute(&mut *connection)
            .await?;
        drop(connection);
        DbUser::clear_failures(pool, self.id, user.id).await?;
        User::try_from(&user).map(Some)
    }
}
