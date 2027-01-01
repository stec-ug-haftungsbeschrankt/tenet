//! Tests of storage validation and provisioning (issue #35).

use std::path::PathBuf;

use diesel_async::{RunQueryDsl, SimpleAsyncConnection};

use crate::{
    EncryptionKey, Storage, Tenant, Tenet, TenetError,
    tests::{connect, test_harness},
};

fn rejected<T>(result: Result<T, TenetError>) -> bool {
    matches!(result, Err(TenetError::Validation(_)))
}

async fn tenant(url: &str, root: Option<PathBuf>) -> Tenant {
    let mut builder = Tenet::builder(url).encryption_key(EncryptionKey::new([4; 32]));
    if let Some(root) = root {
        builder = builder.storage_root(root);
    }
    let tenet = builder.connect().await.unwrap();
    tenet.create_tenant("a".to_string()).await.unwrap()
}

#[derive(diesel::QueryableByName)]
struct Count {
    #[diesel(sql_type = diesel::sql_types::BigInt)]
    n: i64,
}

async fn count(url: &str, query: &str) -> i64 {
    let row: Count = diesel::sql_query(query)
        .get_result(&mut connect(url).await)
        .await
        .unwrap();
    row.n
}

#[tokio::test]
async fn invalid_storage_records_are_rejected_test() {
    test_harness(async |url| {
        let tenant = tenant(&url, None).await;
        let id = tenant.id;
        for input in [
            Storage::new_json_file("", id),
            Storage::new_postgresql_database(" ", id),
            Storage::new_postgresql_schema(&url, "x\"; DROP SCHEMA public", id),
            Storage::new_postgresql_table_prefix(&url, "Shop-", id),
        ] {
            assert!(rejected(tenant.add_storage(&input).await), "{input:?}");
        }

        let mut stored = tenant
            .add_storage(&Storage::new_json_file("a.json", id))
            .await
            .unwrap();
        stored.schema = Some("shop".to_string());
        assert!(rejected(tenant.update_storage(&stored).await));
        // File storages need a configured root.
        assert!(rejected(tenant.provision_storage(stored.id).await));
    })
    .await;
}

#[tokio::test]
async fn files_are_created_inside_the_root_only_test() {
    test_harness(async |url| {
        let base = std::env::temp_dir().join(format!("tenet-{}", uuid::Uuid::new_v4().simple()));
        let root = base.join("root");
        let outside = base.join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        let tenant = tenant(&url, Some(root.clone())).await;
        let id = tenant.id;
        let provision = async |storage: Storage| {
            let stored = tenant.add_storage(&storage).await.unwrap();
            tenant.provision_storage(stored.id).await
        };

        provision(Storage::new_json_file("t/a.json", id))
            .await
            .unwrap();
        assert_eq!(
            "{}\n",
            std::fs::read_to_string(root.join("t/a.json")).unwrap()
        );
        std::fs::write(root.join("t/a.json"), "data").unwrap();
        provision(Storage::new_json_file("t/a.json", id))
            .await
            .unwrap();
        assert_eq!(
            "data",
            std::fs::read_to_string(root.join("t/a.json")).unwrap()
        );

        provision(Storage::new_sqlite_database("a.db", id))
            .await
            .unwrap();
        assert_eq!(0, std::fs::metadata(root.join("a.db")).unwrap().len());

        for path in ["../x", "/tmp/x", "t/../../x", "link/x", "link/sub/x", "t"] {
            assert!(
                rejected(provision(Storage::new_json_file(path, id)).await),
                "{path}"
            );
        }
        assert_eq!(0, std::fs::read_dir(&outside).unwrap().count());
        std::fs::remove_dir_all(&base).unwrap();
    })
    .await;
}

#[tokio::test]
async fn postgres_storages_are_created_test() {
    test_harness(async |url| {
        let tenant = tenant(&url, None).await;
        let id = tenant.id;
        let (server, _) = url.rsplit_once('/').unwrap();
        let database = format!("tenet_storage_{}", uuid::Uuid::new_v4().simple());
        let target = format!("{server}/{database}");

        for input in [
            Storage::new_postgresql_database(&target, id),
            Storage::new_postgresql_schema(&target, "shop", id),
            Storage::new_postgresql_table_prefix(&target, "shop_", id),
        ] {
            let stored = tenant.add_storage(&input).await.unwrap();
            // Twice: provisioning again changes nothing.
            tenant.provision_storage(stored.id).await.unwrap();
            tenant.provision_storage(stored.id).await.unwrap();
        }
        let schemas = "SELECT count(*) AS n FROM pg_namespace WHERE nspname = 'shop'";
        assert_eq!(1, count(&target, schemas).await);

        connect(&url)
            .await
            .batch_execute(&format!("DROP DATABASE {database} WITH (FORCE)"))
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn unusable_database_connection_strings_are_rejected_test() {
    test_harness(async |url| {
        let tenant = tenant(&url, None).await;
        let (server, _) = url.rsplit_once('/').unwrap();
        for connection_string in ["not a connection string", server] {
            let input = Storage::new_postgresql_database(connection_string, tenant.id);
            let stored = tenant.add_storage(&input).await.unwrap();
            assert!(
                rejected(tenant.provision_storage(stored.id).await),
                "{connection_string}"
            );
        }
    })
    .await;
}
