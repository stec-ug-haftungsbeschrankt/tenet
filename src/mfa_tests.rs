//! Tests of the second factor (issue #33).

use std::time::Duration;

use totp_rs::{Builder, Secret};

use crate::{
    Authentication, EncryptionKey, LockoutPolicy, NewUser, Tenant, Tenet, TenetError, User,
    tests::test_harness,
};

const PASSWORD: &str = "password-1";

/// A code `offset` time steps away from now. Waits if the current step is about
/// to end, so that the offset still holds when the code is checked.
async fn code(secret: &str, offset: i64) -> String {
    let now = || jiff::Timestamp::now().as_second();
    if now() % 30 > 25 {
        tokio::time::sleep(Duration::from_secs(6)).await;
    }
    Builder::new()
        .with_secret(Secret::try_from_base32(secret).unwrap())
        .build()
        .unwrap()
        .generate(u64::try_from(now() + 30 * offset).unwrap())
        .to_string()
}

async fn account(url: String, attempts: u32) -> (Tenant, User) {
    let tenet = Tenet::builder(url)
        .encryption_key(EncryptionKey::new([3; 32]))
        .lockout(Some(LockoutPolicy {
            max_attempts: attempts,
            duration: Duration::from_secs(3600),
        }))
        .connect()
        .await
        .unwrap();
    let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
    let user = tenant
        .add_user(&NewUser::new("a@example.com", "A", PASSWORD))
        .await
        .unwrap();
    (tenant, user)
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

async fn complete(tenant: &Tenant, challenge: &str, code: &str) -> bool {
    tenant
        .complete_second_factor(challenge, code)
        .await
        .unwrap()
        .is_some()
}

#[tokio::test]
async fn totp_is_required_after_confirmation_test() {
    test_harness(async |url| {
        let (tenant, user) = account(url, 20).await;
        let enrollment = tenant
            .start_totp_enrollment(user.id, "Example")
            .await
            .unwrap();
        let secret = enrollment.secret.clone();
        assert!(enrollment.url.starts_with("otpauth://totp/"));
        assert!(!format!("{enrollment:?}").contains(&secret));

        // Not active before it is confirmed.
        assert!(authenticate(&tenant).await.into_user().is_some());
        assert!(matches!(
            tenant.confirm_totp(user.id, "000000x").await,
            Err(TenetError::InvalidCredentials)
        ));
        let recovery = tenant
            .confirm_totp(user.id, &code(&secret, -1).await)
            .await
            .unwrap();
        assert_eq!(10, recovery.len());
        assert!(matches!(
            tenant.start_totp_enrollment(user.id, "Example").await,
            Err(TenetError::AlreadyExists(_))
        ));

        let first = challenge(&tenant).await;
        assert!(!complete(&tenant, &first, "not a code").await);
        assert!(!complete(&tenant, "unknown", &code(&secret, 0).await).await);
        let current = code(&secret, 0).await;
        assert!(complete(&tenant, &first, &current).await);
        // Neither the challenge nor the code works twice.
        assert!(!complete(&tenant, &first, &code(&secret, 1).await).await);
        let second = challenge(&tenant).await;
        assert!(!complete(&tenant, &second, &current).await);

        assert!(complete(&tenant, &second, &recovery[0].to_uppercase()).await);
        let third = challenge(&tenant).await;
        assert!(!complete(&tenant, &third, &recovery[0]).await);
        assert!(complete(&tenant, &third, &recovery[1]).await);

        tenant.disable_totp(user.id).await.unwrap();
        assert!(authenticate(&tenant).await.into_user().is_some());
    })
    .await;
}

#[tokio::test]
async fn knowing_the_password_does_not_allow_unlimited_guesses_test() {
    test_harness(async |url| {
        let (tenant, user) = account(url, 3).await;
        let secret = tenant
            .start_totp_enrollment(user.id, "Example")
            .await
            .unwrap()
            .secret;
        tenant
            .confirm_totp(user.id, &code(&secret, -1).await)
            .await
            .unwrap();

        // A correct password between the guesses must not reset the count.
        let mut last = String::new();
        for _ in 0..3 {
            last = challenge(&tenant).await;
            assert!(!complete(&tenant, &last, "wrong").await);
        }
        assert!(matches!(
            authenticate(&tenant).await,
            Authentication::Rejected
        ));
        assert!(!complete(&tenant, &last, &code(&secret, 0).await).await);
    })
    .await;
}
