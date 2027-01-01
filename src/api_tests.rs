//! Tests of public API that the other test modules do not reach.

use std::sync::{Arc, Mutex};

use crate::{
    Authentication, EncryptionKey, NewUser, ProvisionFuture, Storage, StorageBackend, Tenet,
    TenetError, rustls, tests::test_harness,
};

const PASSWORD: &str = "password-1";

#[tokio::test]
async fn users_are_found_by_email_within_their_tenant_only_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url).await;
        let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
        let other = tenet.create_tenant("b".to_string()).await.unwrap();
        let user = tenant
            .add_user(&NewUser::new("a@example.com", "A", PASSWORD))
            .await
            .unwrap();

        let found = tenant.get_user_by_email(" A@Example.com ").await.unwrap();
        assert_eq!(user.id, found.id);
        assert!(matches!(
            other.get_user_by_email("a@example.com").await,
            Err(TenetError::NotFoundError)
        ));
    })
    .await;
}

#[tokio::test]
async fn debug_output_contains_no_secrets_test() {
    test_harness(async |url| {
        let tenet = Tenet::builder(url)
            .encryption_key(EncryptionKey::new([7; 32]))
            .connect()
            .await
            .unwrap();
        // The connection string holds the database password.
        assert_eq!("Tenet { .. }", format!("{tenet:?}"));

        let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
        let user = tenant
            .add_user(&NewUser::new("a@example.com", "A", PASSWORD))
            .await
            .unwrap();
        let authenticated = format!("{:?}", Authentication::Authenticated(user.clone()));
        assert!(authenticated.starts_with("Authenticated("));
        assert!(!authenticated.contains("argon2"));
        assert_eq!("Rejected", format!("{:?}", Authentication::Rejected));

        let pending = format!(
            "{:?}",
            Authentication::SecondFactorRequired {
                user_id: user.id,
                challenge: "top-secret-challenge".to_string(),
            }
        );
        assert!(pending.contains(&user.id.to_string()));
        assert!(!pending.contains("top-secret-challenge"));

        // Nothing to regenerate without a second factor.
        assert!(matches!(
            tenant.regenerate_recovery_codes(user.id).await,
            Err(TenetError::NotFoundError)
        ));
        // Too long to be anyone's password.
        let result = tenant
            .authenticate_user("a@example.com".to_string(), "x".repeat(129))
            .await
            .unwrap();
        assert!(matches!(result, Authentication::Rejected));
    })
    .await;
}

/// Records what it is asked to provision.
#[derive(Debug, Default)]
struct RecordingBackend(Mutex<Vec<uuid::Uuid>>);

impl StorageBackend for RecordingBackend {
    fn provision<'a>(&'a self, storage: &'a Storage) -> ProvisionFuture<'a> {
        self.0.lock().unwrap().push(storage.id);
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn own_storage_backend_and_tls_configuration_are_used_test() {
    test_harness(async |url| {
        let backend = Arc::new(RecordingBackend::default());
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(rustls::RootCertStore::empty())
        .with_no_client_auth();
        let tenet = Tenet::builder(url)
            .encryption_key(EncryptionKey::new([7; 32]))
            .storage_backend(backend.clone())
            .tls_config(tls)
            .connect()
            .await
            .unwrap();
        let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
        let storage = tenant
            .add_storage(&Storage::new_json_file("a.json", tenant.id))
            .await
            .unwrap();

        tenant.provision_storage(storage.id).await.unwrap();

        assert_eq!(vec![storage.id], *backend.0.lock().unwrap());
    })
    .await;
}
