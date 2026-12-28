//! No tenant can read another tenant's records (issue #24).

use uuid::Uuid;

use crate::{
    Application, EncryptionKey, NewUser, Role, Storage, Tenant, Tenet, TenetError, User,
    application_type::ApplicationType, role_type::RoleType, storage_type::StorageType,
    tests::test_harness,
};

struct Records {
    tenant: Tenant,
    storage: Storage,
    application: Application,
    user: User,
    role: Role,
}

async fn records(tenet: &Tenet, name: &str) -> Records {
    let tenant = tenet.create_tenant(name.to_string()).await.unwrap();
    let storage = tenant
        .add_storage(&Storage::new_json_file(name, tenant.id))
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
        .add_user(&NewUser::new(
            format!("{name}@example.com"),
            name,
            "password",
        ))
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
    Records {
        tenant,
        storage,
        application,
        user,
        role,
    }
}

fn not_found<T>(result: Result<T, TenetError>) -> bool {
    matches!(result, Err(TenetError::NotFoundError))
}

fn ids<T>(items: &[T], id: impl Fn(&T) -> Uuid) -> Vec<Uuid> {
    items.iter().map(id).collect()
}

#[tokio::test]
async fn reads_are_limited_to_the_own_tenant_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url).await;
        let a = records(&tenet, "a").await;
        let b = records(&tenet, "b").await;

        for (own, other) in [(&a, &b), (&b, &a)] {
            let tenant = &own.tenant;
            assert_eq!(vec![own.user.id], tenant.get_user_ids().await.unwrap());
            assert_eq!(
                vec![own.user.id],
                ids(&tenant.get_users().await.unwrap(), |u| u.id)
            );
            assert_eq!(
                vec![own.storage.id],
                ids(&tenant.get_storages().await.unwrap(), |s| s.id)
            );
            assert_eq!(
                vec![own.application.id],
                ids(&tenant.get_applications().await.unwrap(), |a| a.id)
            );
            assert_eq!(
                vec![own.role.id],
                ids(&tenant.get_roles().await.unwrap(), |r| r.id)
            );

            assert!(not_found(tenant.get_user_by_id(other.user.id).await));
            assert!(not_found(tenant.get_storage_by_id(other.storage.id).await));
            assert!(not_found(
                tenant.get_application_by_id(other.application.id).await
            ));
            assert!(not_found(tenant.get_role_by_id(other.role.id).await));
            assert!(
                tenant
                    .get_roles_for_user(other.user.id)
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert!(
                !tenant
                    .contains_username(other.user.email.clone())
                    .await
                    .unwrap()
            );
            assert!(
                tenant
                    .authenticate_user(other.user.email.clone(), "password".to_string())
                    .await
                    .unwrap()
                    .into_user()
                    .is_none()
            );
        }
    })
    .await;
}

#[tokio::test]
async fn every_storage_kind_can_be_stored_test() {
    test_harness(async |url| {
        let tenet = Tenet::try_new_with_key(url, EncryptionKey::new([1; 32]))
            .await
            .unwrap();
        let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
        let id = tenant.id;
        let database = "postgres://u:p@h/d";

        for input in [
            Storage::new_json_file("a.json", id),
            Storage::new_sqlite_database("a.db", id),
            Storage::new_postgresql_database(database, id),
            Storage::new_postgresql_schema(database, "shop", id),
            Storage::new_postgresql_table_prefix(database, "shop_", id),
        ] {
            let stored = tenant.add_storage(&input).await.unwrap();
            let loaded = tenant.get_storage_by_id(stored.id).await.unwrap();
            assert_eq!(input.storage_type, loaded.storage_type);
            assert_eq!(input.path, loaded.path);
            assert_eq!(input.connection_string, loaded.connection_string);
            assert_eq!(input.schema, loaded.schema);
            assert_eq!(input.table_prefix, loaded.table_prefix);
        }
        let kinds: Vec<StorageType> = tenant
            .get_storages()
            .await
            .unwrap()
            .into_iter()
            .map(|s| s.storage_type)
            .collect();
        assert_eq!(5, kinds.len());
    })
    .await;
}
