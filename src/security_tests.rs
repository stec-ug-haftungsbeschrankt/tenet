//! Negative tests for issues #13 to #16.

use diesel::{ExpressionMethods, QueryDsl, migration::Migration};
use diesel_async::{
    AsyncPgConnection, RunQueryDsl, SimpleAsyncConnection,
    async_connection_wrapper::AsyncConnectionWrapper,
};
use diesel_migrations::MigrationHarness;
use uuid::Uuid;

use crate::{
    Application, EncryptionKey, NewUser, Role, Storage, Tenant, Tenet, TenetError, User,
    application_type::ApplicationType,
    postgresql::{
        database::MIGRATIONS,
        dbapplication::{DbApplication, DbApplicationMessage},
        dbrole::{DbRole, DbRoleMessage},
        dbstorage::{DbStorage, DbStorageMessage},
        dbuser::DbUser,
    },
    role_type::RoleType,
    schema::{storages, users},
    tests::{connect, test_harness},
};

const PASSWORD: &str = "plaintext-secret-4711";

/// One tenant with one record of each kind.
struct Fixture {
    tenant: Tenant,
    storage: Storage,
    application: Application,
    user: User,
    role: Role,
}

async fn fixture(tenet: &Tenet, name: &str) -> Fixture {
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
        .add_user(&NewUser::new(format!("{name}@example.com"), name, PASSWORD))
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
    Fixture {
        tenant,
        storage,
        application,
        user,
        role,
    }
}

fn assert_not_found<T>(result: Result<T, TenetError>) {
    assert!(
        matches!(result, Err(TenetError::NotFoundError)),
        "expected NotFoundError"
    );
}

fn assert_database_error<T>(result: Result<T, TenetError>) {
    assert!(
        matches!(result, Err(TenetError::DatabaseError(_))),
        "expected DatabaseError"
    );
}

#[tokio::test]
async fn foreign_tenant_cannot_delete_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url).await;
        let a = fixture(&tenet, "a").await;
        let b = tenet.create_tenant("b".to_string()).await.unwrap();

        assert_not_found(b.delete_role(a.role.id).await);
        assert!(a.tenant.get_role_by_id(a.role.id).await.is_ok());
        // Without the role nothing references the others, so only the tenant filter protects them.
        a.tenant.delete_role(a.role.id).await.unwrap();

        assert_not_found(b.delete_user(a.user.id).await);
        assert!(a.tenant.get_user_by_id(a.user.id).await.is_ok());
        a.tenant.delete_user(a.user.id).await.unwrap();

        assert_not_found(b.delete_application(a.application.id).await);
        assert!(
            a.tenant
                .get_application_by_id(a.application.id)
                .await
                .is_ok()
        );
        a.tenant.delete_application(a.application.id).await.unwrap();

        assert_not_found(b.delete_storage(a.storage.id).await);
        assert!(a.tenant.get_storage_by_id(a.storage.id).await.is_ok());
        a.tenant.delete_storage(a.storage.id).await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn deleting_unknown_id_returns_not_found_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url).await;
        let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
        let unknown = Uuid::new_v4();

        assert_not_found(tenant.delete_user(unknown).await);
        assert_not_found(tenant.delete_application(unknown).await);
        assert_not_found(tenant.delete_storage(unknown).await);
        assert_not_found(tenant.delete_role(unknown).await);
        assert_not_found(tenant.set_user_verified(unknown).await);
        assert_not_found(tenet.delete_tenant(unknown).await);
    })
    .await;
}

#[tokio::test]
async fn foreign_tenant_cannot_update_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url).await;
        let a = fixture(&tenet, "a").await;
        let b = tenet.create_tenant("b".to_string()).await.unwrap();

        assert_not_found(b.set_user_verified(a.user.id).await);
        assert!(
            !a.tenant
                .get_user_by_id(a.user.id)
                .await
                .unwrap()
                .email_verified
        );

        let storage = DbStorageMessage {
            storage_type: a.storage.storage_type.to_string(),
            path: Some("hijacked".to_string()),
            connection_string: None,
            schema: None,
            table_prefix: None,
            db_tenant_id: b.id,
        };
        assert_not_found(
            DbStorage::update(b.pool().unwrap(), None, b.id, a.storage.id, storage).await,
        );
        assert_eq!(
            a.storage.path,
            a.tenant.get_storage_by_id(a.storage.id).await.unwrap().path
        );

        let application = DbApplicationMessage {
            application_type: a.application.application_type.to_string(),
            storage_id: None,
            db_tenant_id: b.id,
        };
        assert_not_found(
            DbApplication::update(b.pool().unwrap(), b.id, a.application.id, application).await,
        );
        assert_eq!(
            Some(a.storage.id),
            a.tenant
                .get_application_by_id(a.application.id)
                .await
                .unwrap()
                .storage_id
        );

        let role = DbRoleMessage {
            role_type: RoleType::Administrator.to_string(),
            user_id: a.role.user_id,
            application_id: a.role.application_id,
            db_tenant_id: b.id,
        };
        assert_not_found(DbRole::update(b.pool().unwrap(), b.id, a.role.id, role).await);
        assert_eq!(
            RoleType::User,
            a.tenant.get_role_by_id(a.role.id).await.unwrap().role_type
        );
    })
    .await;
}

#[tokio::test]
async fn add_ignores_foreign_tenant_id_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url).await;
        let a = tenet.create_tenant("a".to_string()).await.unwrap();
        let b = tenet.create_tenant("b".to_string()).await.unwrap();

        // Every input claims to belong to tenant A, but is added through B.
        let storage = b
            .add_storage(&Storage::new_json_file("p", a.id))
            .await
            .unwrap();
        let application = b
            .add_application(&Application::new(ApplicationType::Shop, storage.id, a.id))
            .await
            .unwrap();
        let user = b
            .add_user(&NewUser::new("x@example.com", "X", PASSWORD))
            .await
            .unwrap();
        let role = b
            .add_role(&Role::new(
                RoleType::Administrator,
                user.id,
                application.id,
                a.id,
            ))
            .await
            .unwrap();

        assert_eq!(b.id, storage.db_tenant_id);
        assert_eq!(b.id, application.db_tenant_id);
        assert_eq!(b.id, user.db_tenant_id);
        assert_eq!(b.id, role.db_tenant_id);
        assert!(a.get_storages().await.unwrap().is_empty());
        assert!(a.get_applications().await.unwrap().is_empty());
        assert!(a.get_users().await.unwrap().is_empty());
        assert!(a.get_roles().await.unwrap().is_empty());
    })
    .await;
}

#[tokio::test]
async fn add_rejects_references_to_foreign_tenant_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url).await;
        let a = fixture(&tenet, "a").await;
        let b = fixture(&tenet, "b").await;
        let tenant = &b.tenant;

        assert_not_found(
            tenant
                .add_application(&Application::new(
                    ApplicationType::Shop,
                    a.storage.id,
                    tenant.id,
                ))
                .await,
        );
        assert_not_found(
            tenant
                .add_role(&Role::new(
                    RoleType::Administrator,
                    a.user.id,
                    b.application.id,
                    tenant.id,
                ))
                .await,
        );
        assert_not_found(
            tenant
                .add_role(&Role::new(
                    RoleType::Administrator,
                    b.user.id,
                    a.application.id,
                    tenant.id,
                ))
                .await,
        );
        assert_eq!(1, tenant.get_applications().await.unwrap().len());
        assert_eq!(1, tenant.get_roles().await.unwrap().len());
    })
    .await;
}

#[tokio::test]
async fn database_rejects_references_to_foreign_tenant_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url).await;
        let a = fixture(&tenet, "a").await;
        let b = fixture(&tenet, "b").await;
        let pool = b.tenant.pool().unwrap();

        // Bypass the checks in `Tenant` and write through the database layer.
        let db_tenant_id = b.tenant.id;
        assert_database_error(
            DbApplication::create(
                pool,
                DbApplicationMessage {
                    application_type: ApplicationType::Shop.to_string(),
                    storage_id: Some(a.storage.id),
                    db_tenant_id,
                },
            )
            .await,
        );
        for (user_id, application_id) in
            [(a.user.id, b.application.id), (b.user.id, a.application.id)]
        {
            assert_database_error(
                DbRole::create(
                    pool,
                    DbRoleMessage {
                        role_type: RoleType::Administrator.to_string(),
                        user_id,
                        application_id,
                        db_tenant_id,
                    },
                )
                .await,
            );
        }
    })
    .await;
}

/// Applies all migrations except the tenant-scoped foreign keys and inserts
/// two tenants with a storage in the first one.
async fn legacy_database(url: &str) -> AsyncPgConnection {
    let mut wrapper = AsyncConnectionWrapper::<AsyncPgConnection>::from(connect(url).await);
    tokio::task::spawn_blocking(move || {
        while wrapper.pending_migrations(MIGRATIONS).unwrap()[0]
            .name()
            .version()
            .to_string()
            != "20261227000000"
        {
            wrapper.run_next_migration(MIGRATIONS).unwrap();
        }
    })
    .await
    .unwrap();

    let mut connection = connect(url).await;
    connection
        .batch_execute(
            "INSERT INTO tenants (id, title) VALUES
                ('00000000-0000-0000-0000-00000000000a', 'a'),
                ('00000000-0000-0000-0000-00000000000b', 'b');
             INSERT INTO storages (id, storage_type, db_tenant_id) VALUES
                ('00000000-0000-0000-0000-0000000000a1', 'JsonFile',
                 '00000000-0000-0000-0000-00000000000a');",
        )
        .await
        .unwrap();
    connection
}

#[tokio::test]
async fn migration_accepts_consistent_existing_data_test() {
    test_harness(async |url| {
        let mut connection = legacy_database(&url).await;
        connection
            .batch_execute(
                "INSERT INTO applications (application_type, storage_id, db_tenant_id) VALUES
                    ('Shop', '00000000-0000-0000-0000-0000000000a1',
                     '00000000-0000-0000-0000-00000000000a');",
            )
            .await
            .unwrap();

        Tenet::try_new(url).await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn migration_stops_on_cross_tenant_data_test() {
    test_harness(async |url| {
        let mut connection = legacy_database(&url).await;
        connection
            .batch_execute(
                "INSERT INTO applications (application_type, storage_id, db_tenant_id) VALUES
                    ('Shop', '00000000-0000-0000-0000-0000000000a1',
                     '00000000-0000-0000-0000-00000000000b');",
            )
            .await
            .unwrap();

        let error = Tenet::try_new(url.clone()).await.unwrap_err().to_string();
        assert!(error.contains("applications->storages: 1"), "{error}");

        connection
            .batch_execute("DELETE FROM applications;")
            .await
            .unwrap();
        Tenet::try_new(url).await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn outputs_contain_no_password_or_hash_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url).await;
        let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
        let new_user = NewUser::new("x@example.com", "X", PASSWORD);

        let added = tenant.add_user(&new_user).await.unwrap();
        let by_id = tenant.get_user_by_id(added.id).await.unwrap();
        let listed = tenant.get_users().await.unwrap();
        let authenticated = tenant
            .authenticate_user("x@example.com".to_string(), PASSWORD.to_string())
            .await
            .unwrap()
            .into_user()
            .unwrap();

        for output in [
            serde_json::to_string(&added).unwrap(),
            serde_json::to_string(&by_id).unwrap(),
            serde_json::to_string(&listed).unwrap(),
            serde_json::to_string(&authenticated).unwrap(),
            format!("{added:?}{by_id:?}{listed:?}{authenticated:?}{new_user:?}"),
        ] {
            assert!(!output.contains("$argon2"), "{output}");
            assert!(!output.contains(PASSWORD), "{output}");
            assert!(!output.contains("\"password\""), "{output}");
        }
    })
    .await;
}

#[tokio::test]
async fn set_user_verified_verifies_user_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url).await;
        let a = fixture(&tenet, "a").await;
        assert!(!a.user.email_verified);

        a.tenant.set_user_verified(a.user.id).await.unwrap();

        let user = a.tenant.get_user_by_id(a.user.id).await.unwrap();
        assert!(user.email_verified);
        assert!(user.updated_at.is_some());
        // Verifying must not touch the stored password.
        assert!(
            a.tenant
                .authenticate_user(a.user.email.clone(), PASSWORD.to_string())
                .await
                .unwrap()
                .into_user()
                .is_some()
        );
    })
    .await;
}

#[tokio::test]
async fn old_password_hashes_are_upgraded_on_login_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url.clone()).await;
        let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
        let email = "x@example.com".to_string();
        let user = tenant
            .add_user(&NewUser::new(&email, "X", PASSWORD))
            .await
            .unwrap();
        let pool = tenant.pool().unwrap();
        let stored = async || {
            DbUser::find(pool, tenant.id, user.id)
                .await
                .unwrap()
                .password
        };
        assert!(
            stored()
                .await
                .starts_with("$argon2id$v=19$m=19456,t=2,p=1$")
        );

        let old = argon2::hash_encoded(
            PASSWORD.as_bytes(),
            b"0123456789abcdef",
            &argon2::Config::original(),
        )
        .unwrap();
        diesel::update(users::table)
            .set(users::password.eq(&old))
            .execute(&mut connect(&url).await)
            .await
            .unwrap();

        let wrong = tenant
            .authenticate_user(email.clone(), "wrong".to_string())
            .await;
        assert!(wrong.unwrap().into_user().is_none());
        assert_eq!(old, stored().await);

        let login = async || {
            tenant
                .authenticate_user(email.clone(), PASSWORD.to_string())
                .await
        };
        assert!(login().await.unwrap().into_user().is_some());
        assert!(
            stored()
                .await
                .starts_with("$argon2id$v=19$m=19456,t=2,p=1$")
        );
        assert!(login().await.unwrap().into_user().is_some());
    })
    .await;
}

#[tokio::test]
async fn authentication_of_unknown_user_takes_comparable_time_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url).await;
        let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
        tenant
            .add_user(&NewUser::new("x@example.com", "X", PASSWORD))
            .await
            .unwrap();
        let fastest = async |email: &str| {
            let mut times = Vec::new();
            for _ in 0..3 {
                let start = std::time::Instant::now();
                let user = tenant
                    .authenticate_user(email.to_string(), "wrong".to_string())
                    .await;
                assert!(user.unwrap().into_user().is_none());
                times.push(start.elapsed());
            }
            times.into_iter().min().unwrap()
        };

        let known = fastest("x@example.com").await;
        let unknown = fastest("nobody@example.com").await;
        assert!(unknown > known / 3, "known {known:?}, unknown {unknown:?}");
        assert!(known > unknown / 3, "known {known:?}, unknown {unknown:?}");
    })
    .await;
}

#[tokio::test]
async fn migration_stops_on_duplicate_role_assignments_test() {
    test_harness(async |url| {
        let mut connection = legacy_database(&url).await;
        connection
            .batch_execute(
                "INSERT INTO users (id, email, password, encryption_mode, full_name, db_tenant_id)
                 VALUES ('00000000-0000-0000-0000-0000000000a2', 'a@x.de', 'h', 'Argon2', 'A',
                         '00000000-0000-0000-0000-00000000000a');
                 INSERT INTO applications (id, application_type, db_tenant_id)
                 VALUES ('00000000-0000-0000-0000-0000000000a3', 'Shop',
                         '00000000-0000-0000-0000-00000000000a');
                 INSERT INTO roles (role_type, user_id, application_id, db_tenant_id)
                 SELECT t, '00000000-0000-0000-0000-0000000000a2',
                        '00000000-0000-0000-0000-0000000000a3',
                        '00000000-0000-0000-0000-00000000000a'
                 FROM unnest(ARRAY['User', 'Administrator']) t;",
            )
            .await
            .unwrap();

        let error = Tenet::try_new(url.clone()).await.unwrap_err().to_string();
        assert!(error.contains("1 users with several roles"), "{error}");

        connection
            .batch_execute("DELETE FROM roles WHERE role_type = 'User';")
            .await
            .unwrap();
        Tenet::try_new(url).await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn connection_strings_are_encrypted_and_never_printed_test() {
    test_harness(async |url| {
        const SECRET: &str = "postgres://u:SECRET@h/d";
        let key = || EncryptionKey::new([7; 32]);
        let tenet = Tenet::try_new_with_key(url.clone(), key()).await.unwrap();
        let tenant = tenet.create_tenant("a".to_string()).await.unwrap();
        let input = Storage::new_postgresql_database(SECRET, tenant.id);
        let stored = tenant.add_storage(&input).await.unwrap();

        assert_eq!(Some(SECRET), stored.connection_string.as_deref());
        for output in [
            format!("{input:?}{stored:?}"),
            serde_json::to_string(&stored).unwrap(),
        ] {
            assert!(!output.contains("SECRET"), "{output}");
        }

        let mut connection = connect(&url).await;
        let mut column = async || {
            storages::table
                .select(storages::connection_string)
                .first::<Option<String>>(&mut connection)
                .await
                .unwrap()
                .unwrap()
        };
        assert!(column().await.starts_with("enc:v1:") && !column().await.contains("SECRET"));

        let updated = tenant.update_storage(&stored).await.unwrap();
        assert_eq!(Some(SECRET), updated.connection_string.as_deref());
        assert!(!column().await.contains("SECRET"));

        let without_key = Tenet::new(url.clone())
            .await
            .get_tenant_by_id(tenant.id)
            .await
            .unwrap();
        assert!(matches!(
            without_key.get_storages().await,
            Err(TenetError::EncryptionKeyRequired)
        ));
        assert!(matches!(
            without_key.add_storage(&input).await,
            Err(TenetError::EncryptionKeyRequired)
        ));
        let wrong_key = Tenet::try_new_with_key(url.clone(), EncryptionKey::new([8; 32]))
            .await
            .unwrap()
            .get_tenant_by_id(tenant.id)
            .await
            .unwrap();
        assert!(matches!(
            wrong_key.get_storages().await,
            Err(TenetError::EncryptionError)
        ));

        // A value stored in plain text by an earlier version.
        diesel::update(storages::table)
            .set(storages::connection_string.eq(SECRET))
            .execute(&mut connect(&url).await)
            .await
            .unwrap();
        let tenet = Tenet::try_new_with_key(url.clone(), key()).await.unwrap();
        assert!(column().await.starts_with("enc:v1:"));
        let tenant = tenet.get_tenant_by_id(tenant.id).await.unwrap();
        let loaded = tenant.get_storage_by_id(stored.id).await.unwrap();
        assert_eq!(Some(SECRET), loaded.connection_string.as_deref());
    })
    .await;
}
