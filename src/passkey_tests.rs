//! Tests of passkeys as a second factor (issue #33), with a software key.

use std::sync::Arc;

use webauthn_authenticator_rs::{WebauthnAuthenticator, softpasskey::SoftPasskey};
use webauthn_rs::{WebauthnBuilder, prelude::Url};

use crate::{Authentication, NewUser, Tenant, Tenet, TenetError, User, tests::test_harness};

const PASSWORD: &str = "password-1";

fn origin() -> Url {
    Url::parse("https://example.com").unwrap()
}

async fn account(url: String) -> (Tenet, Tenant, User) {
    let webauthn = WebauthnBuilder::new("example.com", &origin())
        .unwrap()
        .build()
        .unwrap();
    let tenet = Tenet::builder(url)
        .webauthn(Arc::new(webauthn))
        .connect()
        .await
        .unwrap();
    let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
    let user = tenant
        .add_user(&NewUser::new("a@example.com", "A", PASSWORD))
        .await
        .unwrap();
    (tenet, tenant, user)
}

async fn authenticate(tenant: &Tenant) -> Authentication {
    tenant
        .authenticate_user("a@example.com".to_string(), PASSWORD.to_string())
        .await
        .unwrap()
}

async fn challenge(tenant: &Tenant) -> String {
    match authenticate(tenant).await {
        Authentication::SecondFactorRequired { challenge, .. } => challenge,
        other => panic!("expected a challenge, got {other:?}"),
    }
}

#[tokio::test]
async fn passkey_works_as_second_factor_test() {
    test_harness(async |url| {
        let (tenet, tenant, user) = account(url.clone()).await;
        let mut key = SoftPasskey::new(true);

        let request = tenant.start_passkey_registration(user.id).await.unwrap();
        let response = key.do_registration(origin(), request).unwrap();
        let info = tenant
            .finish_passkey_registration(user.id, "Laptop", &response)
            .await
            .unwrap();
        assert!(matches!(
            tenant
                .finish_passkey_registration(user.id, "Again", &response)
                .await,
            Err(TenetError::NotFoundError)
        ));
        assert_eq!(1, tenant.get_passkeys(user.id).await.unwrap().len());

        let login = challenge(&tenant).await;
        let request = tenant
            .start_passkey_authentication(&login)
            .await
            .unwrap()
            .unwrap();
        let answer = key.do_authentication(origin(), request).unwrap();
        let logged_in = tenant
            .finish_passkey_authentication(&login, &answer)
            .await
            .unwrap();
        assert_eq!(Some(user.id), logged_in.map(|u| u.id));
        assert!(
            tenant.get_passkeys(user.id).await.unwrap()[0]
                .last_used_at
                .is_some()
        );

        // Neither the answer nor the challenge works again.
        assert!(
            tenant
                .finish_passkey_authentication(&login, &answer)
                .await
                .unwrap()
                .is_none()
        );
        // An old answer does not fit a new ceremony.
        let login = challenge(&tenant).await;
        tenant.start_passkey_authentication(&login).await.unwrap();
        assert!(
            tenant
                .finish_passkey_authentication(&login, &answer)
                .await
                .unwrap()
                .is_none()
        );

        // Recovery codes work without TOTP.
        let codes = tenant.regenerate_recovery_codes(user.id).await.unwrap();
        assert!(
            tenant
                .complete_second_factor(&login, &codes[0])
                .await
                .unwrap()
                .is_some()
        );

        // Without a relying party the password alone is still not enough.
        let unconfigured = Tenet::new(url)
            .await
            .get_tenant_by_id(tenant.id)
            .await
            .unwrap();
        let login = challenge(&unconfigured).await;
        assert!(matches!(
            unconfigured.start_passkey_authentication(&login).await,
            Err(TenetError::WebauthnNotConfigured)
        ));

        let other = tenet.create_tenant("b".to_string()).await.unwrap();
        assert!(other.get_passkeys(user.id).await.unwrap().is_empty());
        assert!(matches!(
            other.delete_passkey(user.id, info.id).await,
            Err(TenetError::NotFoundError)
        ));
        tenant.delete_passkey(user.id, info.id).await.unwrap();
        assert!(authenticate(&tenant).await.into_user().is_some());
    })
    .await;
}
