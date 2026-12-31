//! Tests of the embedded database migrations.

use diesel_async::{AsyncPgConnection, async_connection_wrapper::AsyncConnectionWrapper};
use diesel_migrations::MigrationHarness;

use crate::{
    postgresql::database::MIGRATIONS,
    tests::{connect, test_harness},
};

#[tokio::test]
async fn migrations_can_be_reverted_and_applied_again_test() {
    test_harness(async |url| {
        let mut connection = AsyncConnectionWrapper::<AsyncPgConnection>::from(connect(&url).await);
        tokio::task::spawn_blocking(move || {
            connection.run_pending_migrations(MIGRATIONS).unwrap();
            connection.revert_all_migrations(MIGRATIONS).unwrap();
            assert!(connection.applied_migrations().unwrap().is_empty());
            connection.run_pending_migrations(MIGRATIONS).unwrap();
            assert!(!connection.has_pending_migration(MIGRATIONS).unwrap());
        })
        .await
        .unwrap();
    })
    .await;
}
