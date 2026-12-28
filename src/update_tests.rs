//! Tests of the update operations (issue #23).

use uuid::Uuid;

use crate::{
    Application, NewUser, Role, Storage, Tenet, TenetError, application_type::ApplicationType,
    role_type::RoleType, storage_type::StorageType, tests::test_harness,
};

fn not_found<T>(result: Result<T, TenetError>) -> bool {
    matches!(result, Err(TenetError::NotFoundError))
}

#[tokio::test]
async fn user_can_be_updated_within_its_tenant_only_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url).await;
        let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
        let other = tenet.create_tenant("b".to_string()).await.unwrap();
        let user = tenant
            .add_user(&NewUser::new("a@example.com", "A", "password-1"))
            .await
            .unwrap();
        tenant
            .add_user(&NewUser::new("taken@example.com", "T", "password-1"))
            .await
            .unwrap();
        tenant.set_user_verified(user.id).await.unwrap();
        let login = async |email: &str, password: &str| {
            tenant
                .authenticate_user(email.to_string(), password.to_string())
                .await
                .unwrap()
                .into_user()
                .is_some()
        };

        assert!(not_found(
            other
                .change_password(user.id, "password-1", "password-2")
                .await
        ));
        assert!(not_found(other.reset_password(user.id, "password-2").await));
        assert!(not_found(other.update_user_profile(user.id, "X").await));
        assert!(not_found(
            other.change_email(user.id, "x@example.com").await
        ));
        assert!(login("a@example.com", "password-1").await);

        assert!(matches!(
            tenant
                .change_password(user.id, "wrong-password", "password-2")
                .await,
            Err(TenetError::InvalidCredentials)
        ));
        assert!(matches!(
            tenant.change_password(user.id, "password-1", "short").await,
            Err(TenetError::Validation(_))
        ));
        tenant
            .change_password(user.id, "password-1", "password-2")
            .await
            .unwrap();
        assert!(login("a@example.com", "password-2").await);
        assert!(!login("a@example.com", "password-1").await);
        tenant.reset_password(user.id, "password-3").await.unwrap();
        assert!(login("a@example.com", "password-3").await);

        let renamed = tenant
            .update_user_profile(user.id, " New Name ")
            .await
            .unwrap();
        assert_eq!("New Name", renamed.full_name);
        assert!(renamed.email_verified);

        assert!(
            tenant
                .change_email(user.id, "A@example.com")
                .await
                .unwrap()
                .email_verified
        );
        assert!(matches!(
            tenant.change_email(user.id, "taken@example.com").await,
            Err(TenetError::AlreadyExists(_))
        ));
        let moved = tenant
            .change_email(user.id, "New@example.com")
            .await
            .unwrap();
        assert_eq!("new@example.com", moved.email);
        assert!(!moved.email_verified);
        assert!(login("new@example.com", "password-3").await);
    })
    .await;
}

#[tokio::test]
async fn records_can_be_updated_within_their_tenant_only_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url).await;
        let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
        let other = tenet.create_tenant("b".to_string()).await.unwrap();
        let storage = tenant
            .add_storage(&Storage::new_json_file("p", tenant.id))
            .await
            .unwrap();
        let foreign_storage = other
            .add_storage(&Storage::new_json_file("p", other.id))
            .await
            .unwrap();
        let application = tenant
            .add_application(&Application::new(
                ApplicationType::Shop,
                storage.id,
                tenant.id,
            ))
            .await
            .unwrap();
        let user = tenant
            .add_user(&NewUser::new("a@example.com", "A", "password"))
            .await
            .unwrap();
        let role = tenant
            .add_role(&Role::new(
                RoleType::User,
                user.id,
                application.id,
                tenant.id,
            ))
            .await
            .unwrap();

        let mut changed = storage.clone();
        changed.storage_type = StorageType::SqliteDatabase;
        changed.path = Some("new.db".to_string());
        assert!(not_found(other.update_storage(&changed).await));
        let updated = tenant.update_storage(&changed).await.unwrap();
        assert_eq!(
            (StorageType::SqliteDatabase, Some("new.db".to_string())),
            (updated.storage_type, updated.path)
        );

        let mut changed = application.clone();
        changed.storage_id = Some(foreign_storage.id);
        assert!(not_found(tenant.update_application(&changed).await));
        changed.storage_id = None;
        assert!(not_found(other.update_application(&changed).await));
        assert_eq!(
            None,
            tenant
                .update_application(&changed)
                .await
                .unwrap()
                .storage_id
        );

        assert!(not_found(
            other.set_role(role.id, RoleType::Administrator).await
        ));
        assert!(not_found(
            tenant.set_role(Uuid::new_v4(), RoleType::User).await
        ));
        let updated = tenant
            .set_role(role.id, RoleType::Administrator)
            .await
            .unwrap();
        assert_eq!(RoleType::Administrator, updated.role_type);
    })
    .await;
}
