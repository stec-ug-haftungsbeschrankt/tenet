//! Connection options, pagination and lookup by title (issue #39).

use std::time::Duration;

use crate::{
    Application, NewUser, Page, Role, Storage, Tenet, TenetError,
    application_type::ApplicationType, role_type::RoleType, tests::test_harness,
};

#[tokio::test]
async fn migrations_can_be_run_separately_test() {
    test_harness(async |url| {
        let tenet = Tenet::builder(url)
            .run_migrations(false)
            .connect()
            .await
            .unwrap();
        assert!(matches!(
            tenet.get_tenant_ids().await,
            Err(TenetError::DatabaseError(_))
        ));

        tenet.migrate().await.unwrap();
        assert!(tenet.get_tenant_ids().await.unwrap().is_empty());
    })
    .await;
}

#[tokio::test]
async fn a_small_pool_serves_many_concurrent_calls_test() {
    test_harness(async |url| {
        let tenet = Tenet::builder(url)
            .max_connections(1)
            // Generous, because the password hashing of tests running in parallel
            // slows this one down. A deadlock on the single connection still
            // fails, only later.
            .connection_timeout(Duration::from_secs(120))
            .connect()
            .await
            .unwrap();
        let tenant = tenet.create_tenant("a".to_string()).await.unwrap();

        // Every task needs the only connection, some of them twice.
        let mut tasks = tokio::task::JoinSet::new();
        for i in 0..5 {
            let tenant = tenant.clone();
            tasks.spawn(async move {
                let email = format!("{i}@example.com");
                let user = tenant
                    .add_user(&NewUser::new(&email, "U", "password"))
                    .await?;
                tenant.change_email(user.id, &email).await?;
                tenant
                    .authenticate_user(email, "password".to_string())
                    .await
            });
        }
        while let Some(result) = tasks.join_next().await {
            assert!(result.unwrap().unwrap().into_user().is_some());
        }
    })
    .await;
}

#[tokio::test]
async fn listings_can_be_paged_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url).await;
        let mut tenants = Vec::new();
        for _ in 0..3 {
            tenants.push(tenet.create_tenant("same".to_string()).await.unwrap());
        }
        let ids: Vec<_> = tenants.iter().map(|t| t.id).collect();
        let page = |limit, offset| Page::new(limit, offset);

        assert_eq!(ids, tenet.get_tenant_ids().await.unwrap());
        assert_eq!(
            ids[..2],
            tenet.get_tenant_ids_page(page(2, 0)).await.unwrap()
        );
        assert_eq!(
            ids[2..],
            tenet.get_tenant_ids_page(page(2, 2)).await.unwrap()
        );
        assert!(
            tenet
                .get_tenant_ids_page(page(2, u64::MAX))
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(3, tenet.get_tenants_by_title("same").await.unwrap().len());
        assert!(tenet.get_tenants_by_title("Same").await.unwrap().is_empty());

        let tenant = &tenants[0];
        let storage = tenant
            .add_storage(&Storage::new_json_file("p", tenant.id))
            .await
            .unwrap();
        for i in 0..2 {
            let application = tenant
                .add_application(&Application::new(
                    ApplicationType::Shop,
                    storage.id,
                    tenant.id,
                ))
                .await
                .unwrap();
            let user = tenant
                .add_user(&NewUser::new(format!("{i}@example.com"), "U", "password"))
                .await
                .unwrap();
            tenant
                .add_role(&Role::new(
                    RoleType::User,
                    user.id,
                    application.id,
                    tenant.id,
                ))
                .await
                .unwrap();
        }
        assert_eq!(1, tenant.get_users_page(page(1, 1)).await.unwrap().len());
        assert_eq!(1, tenant.get_roles_page(page(1, 1)).await.unwrap().len());
        assert_eq!(
            2,
            tenant
                .get_applications_page(page(9, 0))
                .await
                .unwrap()
                .len()
        );
        assert!(
            tenant
                .get_storages_page(page(0, 0))
                .await
                .unwrap()
                .is_empty()
        );
    })
    .await;
}

#[tokio::test]
async fn required_tls_is_not_silently_dropped_test() {
    test_harness(async |url| {
        // The test server does not offer TLS.
        let result = Tenet::try_new(format!("{url}?sslmode=require")).await;
        assert!(matches!(
            result,
            Err(TenetError::DatabaseConnectionError(_))
        ));
    })
    .await;
}
