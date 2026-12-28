//! Tests of the update operations (issue #23).

use uuid::Uuid;

use crate::{
    Application, NewUser, Role, Storage, Tenet, TenetError, application_type::ApplicationType,
    role_type::RoleType, tests::test_harness,
};

fn not_found<T>(result: Result<T, TenetError>) -> bool {
    matches!(result, Err(TenetError::NotFoundError))
}

#[test]
fn user_can_be_updated_within_its_tenant_only_test() {
    test_harness(|url| {
        let tenet = Tenet::new(url);
        let tenant = tenet.create_tenant("a".to_string()).unwrap();
        let other = tenet.create_tenant("b".to_string()).unwrap();
        let user = tenant
            .add_user(&NewUser::new("a@example.com", "A", "password-1"))
            .unwrap();
        tenant
            .add_user(&NewUser::new("taken@example.com", "T", "password-1"))
            .unwrap();
        tenant.set_user_verified(user.id).unwrap();
        let login = |email: &str, password: &str| {
            tenant
                .authenticate_user(email.to_string(), password.to_string())
                .unwrap()
                .is_some()
        };

        assert!(not_found(other.change_password(
            user.id,
            "password-1",
            "password-2"
        )));
        assert!(not_found(other.reset_password(user.id, "password-2")));
        assert!(not_found(other.update_user_profile(user.id, "X")));
        assert!(not_found(other.change_email(user.id, "x@example.com")));
        assert!(login("a@example.com", "password-1"));

        assert!(matches!(
            tenant.change_password(user.id, "wrong-password", "password-2"),
            Err(TenetError::InvalidCredentials)
        ));
        assert!(matches!(
            tenant.change_password(user.id, "password-1", "short"),
            Err(TenetError::Validation(_))
        ));
        tenant
            .change_password(user.id, "password-1", "password-2")
            .unwrap();
        assert!(login("a@example.com", "password-2"));
        assert!(!login("a@example.com", "password-1"));
        tenant.reset_password(user.id, "password-3").unwrap();
        assert!(login("a@example.com", "password-3"));

        let renamed = tenant.update_user_profile(user.id, " New Name ").unwrap();
        assert_eq!("New Name", renamed.full_name);
        assert!(renamed.email_verified);

        assert!(
            tenant
                .change_email(user.id, "A@example.com")
                .unwrap()
                .email_verified
        );
        assert!(matches!(
            tenant.change_email(user.id, "taken@example.com"),
            Err(TenetError::AlreadyExists(_))
        ));
        let moved = tenant.change_email(user.id, "New@example.com").unwrap();
        assert_eq!("new@example.com", moved.email);
        assert!(!moved.email_verified);
        assert!(login("new@example.com", "password-3"));
    });
}

#[test]
fn records_can_be_updated_within_their_tenant_only_test() {
    test_harness(|url| {
        let tenet = Tenet::new(url);
        let tenant = tenet.create_tenant("a".to_string()).unwrap();
        let other = tenet.create_tenant("b".to_string()).unwrap();
        let storage = tenant
            .add_storage(&Storage::new_json_file("p", tenant.id))
            .unwrap();
        let foreign_storage = other
            .add_storage(&Storage::new_json_file("p", other.id))
            .unwrap();
        let application = tenant
            .add_application(&Application::new(
                ApplicationType::Shop,
                storage.id,
                tenant.id,
            ))
            .unwrap();
        let user = tenant
            .add_user(&NewUser::new("a@example.com", "A", "password"))
            .unwrap();
        let role = tenant
            .add_role(&Role::new(
                RoleType::User,
                user.id,
                application.id,
                tenant.id,
            ))
            .unwrap();

        let mut changed = storage.clone();
        changed.path = None;
        changed.schema = Some("s".to_string());
        assert!(not_found(other.update_storage(&changed)));
        let updated = tenant.update_storage(&changed).unwrap();
        assert_eq!(
            (None, Some("s".to_string())),
            (updated.path, updated.schema)
        );

        let mut changed = application.clone();
        changed.storage_id = Some(foreign_storage.id);
        assert!(not_found(tenant.update_application(&changed)));
        changed.storage_id = None;
        assert!(not_found(other.update_application(&changed)));
        assert_eq!(
            None,
            tenant.update_application(&changed).unwrap().storage_id
        );

        assert!(not_found(other.set_role(role.id, RoleType::Administrator)));
        assert!(not_found(tenant.set_role(Uuid::new_v4(), RoleType::User)));
        let updated = tenant.set_role(role.id, RoleType::Administrator).unwrap();
        assert_eq!(RoleType::Administrator, updated.role_type);
    });
}
