//! Tests of the account lifecycle (issue #33).

use std::time::Duration;

use crate::{
    LockoutPolicy, NewUser, Tenant, Tenet, TenetError, User,
    tests::{connect, test_harness},
};
use diesel_async::SimpleAsyncConnection;

const PASSWORD: &str = "password-1";
const HOUR: Duration = Duration::from_secs(3600);

async fn account(tenet: &Tenet) -> (Tenant, User) {
    let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
    let user = tenant
        .add_user(&NewUser::new("a@example.com", "A", PASSWORD))
        .await
        .unwrap();
    (tenant, user)
}

async fn login(tenant: &Tenant, password: &str) -> bool {
    tenant
        .authenticate_user("a@example.com".to_string(), password.to_string())
        .await
        .unwrap()
        .into_user()
        .is_some()
}

fn not_found<T>(result: Result<T, TenetError>) -> bool {
    matches!(result, Err(TenetError::NotFoundError))
}

#[tokio::test]
async fn tokens_work_once_for_their_purpose_and_tenant_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url.clone()).await;
        let (tenant, user) = account(&tenet).await;
        let other = tenet.create_tenant("b".to_string()).await.unwrap();

        let first = tenant
            .create_email_verification_token(user.id, HOUR)
            .await
            .unwrap();
        let token = tenant
            .create_email_verification_token(user.id, HOUR)
            .await
            .unwrap();
        assert!(not_found(tenant.verify_email(&first).await));
        assert!(not_found(other.verify_email(&token).await));
        assert!(not_found(
            tenant.reset_password_with_token(&token, "password-2").await
        ));
        assert!(tenant.verify_email(&token).await.unwrap().email_verified);
        assert!(not_found(tenant.verify_email(&token).await));
        assert!(not_found(
            other.create_password_reset_token(user.id, HOUR).await
        ));

        let token = tenant
            .create_password_reset_token(user.id, HOUR)
            .await
            .unwrap();
        assert!(matches!(
            tenant.reset_password_with_token(&token, "short").await,
            Err(TenetError::Validation(_))
        ));
        let (_, session) = tenant.create_session(user.id, HOUR).await.unwrap();
        tenant
            .reset_password_with_token(&token, "password-2")
            .await
            .unwrap();
        assert!(login(&tenant, "password-2").await);
        assert!(
            tenant
                .authenticate_session(&session)
                .await
                .unwrap()
                .is_none()
        );

        let expired = tenant
            .create_password_reset_token(user.id, Duration::ZERO)
            .await
            .unwrap();
        assert!(not_found(
            tenant
                .reset_password_with_token(&expired, "password-3")
                .await
        ));

        // A token sent to an old address does not verify a new one.
        let token = tenant
            .create_email_verification_token(user.id, HOUR)
            .await
            .unwrap();
        tenant
            .change_email(user.id, "new@example.com")
            .await
            .unwrap();
        assert!(not_found(tenant.verify_email(&token).await));

        assert!(matches!(
            tenant
                .create_password_reset_token(user.id, Duration::MAX)
                .await,
            Err(TenetError::Validation(_))
        ));
    })
    .await;
}

#[tokio::test]
async fn sessions_can_be_checked_and_revoked_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url.clone()).await;
        let (tenant, user) = account(&tenet).await;
        let other = tenet.create_tenant("b".to_string()).await.unwrap();
        let valid = async |tenant: &Tenant, token: &str| {
            tenant.authenticate_session(token).await.unwrap().is_some()
        };

        let (first, first_token) = tenant.create_session(user.id, HOUR).await.unwrap();
        let (_, second_token) = tenant.create_session(user.id, HOUR).await.unwrap();
        let (_, expired) = tenant
            .create_session(user.id, Duration::ZERO)
            .await
            .unwrap();
        assert!(valid(&tenant, &first_token).await);
        assert!(!valid(&other, &first_token).await);
        assert!(!valid(&tenant, &expired).await);
        assert!(!valid(&tenant, "unknown").await);
        assert_eq!(2, tenant.get_sessions(user.id).await.unwrap().len());
        assert!(other.get_sessions(user.id).await.unwrap().is_empty());

        assert!(not_found(other.revoke_session(first.id).await));
        tenant.revoke_session(first.id).await.unwrap();
        assert!(!valid(&tenant, &first_token).await);
        assert!(valid(&tenant, &second_token).await);

        other.revoke_user_sessions(user.id).await.unwrap();
        assert!(valid(&tenant, &second_token).await);
        tenant
            .change_password(user.id, PASSWORD, "password-2")
            .await
            .unwrap();
        assert!(!valid(&tenant, &second_token).await);

        let (_, token) = tenant.create_session(user.id, HOUR).await.unwrap();
        assert!(not_found(other.disable_user(user.id).await));
        tenant.disable_user(user.id).await.unwrap();
        assert!(!valid(&tenant, &token).await);
        assert!(!login(&tenant, "password-2").await);
        assert!(not_found(tenant.create_session(user.id, HOUR).await));
        tenant.enable_user(user.id).await.unwrap();
        assert!(login(&tenant, "password-2").await);
    })
    .await;
}

#[tokio::test]
async fn repeated_failures_lock_the_account_test() {
    test_harness(async |url| {
        let policy = LockoutPolicy {
            max_attempts: 3,
            duration: HOUR,
        };
        let tenet = Tenet::builder(url.clone())
            .lockout(Some(policy))
            .connect()
            .await
            .unwrap();
        let (tenant, user) = account(&tenet).await;

        // A success in between resets the count.
        for _ in 0..2 {
            assert!(!login(&tenant, "wrong-password").await);
            assert!(!login(&tenant, "wrong-password").await);
            assert!(login(&tenant, PASSWORD).await);
        }
        for _ in 0..3 {
            assert!(!login(&tenant, "wrong-password").await);
        }
        assert!(!login(&tenant, PASSWORD).await);
        assert!(matches!(
            tenant
                .change_password(user.id, PASSWORD, "password-2")
                .await,
            Err(TenetError::InvalidCredentials)
        ));

        tenant.unlock_user(user.id).await.unwrap();
        assert!(login(&tenant, PASSWORD).await);

        // The lock ends by itself.
        for _ in 0..3 {
            assert!(!login(&tenant, "wrong-password").await);
        }
        connect(&url)
            .await
            .batch_execute("UPDATE users SET locked_until = '2000-01-01'")
            .await
            .unwrap();
        assert!(login(&tenant, PASSWORD).await);

        let unlimited = Tenet::builder(url.clone())
            .lockout(None)
            .connect()
            .await
            .unwrap()
            .get_tenant_by_id(tenant.id)
            .await
            .unwrap();
        for _ in 0..5 {
            assert!(!login(&unlimited, "wrong-password").await);
        }
        assert!(login(&unlimited, PASSWORD).await);
    })
    .await;
}
