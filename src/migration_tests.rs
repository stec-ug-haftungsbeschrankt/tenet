//! Tests of the embedded database migrations.

use diesel::{Connection, PgConnection};
use diesel_migrations::MigrationHarness;

use crate::{postgresql::database::MIGRATIONS, tests::test_harness};

#[test]
fn migrations_can_be_reverted_and_applied_again_test() {
    test_harness(|url| {
        let mut connection = PgConnection::establish(&url).unwrap();

        connection.run_pending_migrations(MIGRATIONS).unwrap();
        connection.revert_all_migrations(MIGRATIONS).unwrap();
        assert!(connection.applied_migrations().unwrap().is_empty());
        connection.run_pending_migrations(MIGRATIONS).unwrap();
        assert!(!connection.has_pending_migration(MIGRATIONS).unwrap());
    });
}
