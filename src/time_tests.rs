//! Database round trips of timestamps and their serialized form (issue #70).

use jiff::civil::DateTime;
use serde_json::Value;

use crate::{Tenet, tests::test_harness};

/// The timestamp survives serializing and parsing, in the documented format.
fn assert_format(json: &Value, field: &str, expected: DateTime) {
    let text = json[field].as_str().expect("timestamp is not a string");
    assert_eq!(expected, text.parse::<DateTime>().unwrap());
    // "YYYY-MM-DDTHH:MM:SS", optionally with 3 or 6 digits of a second.
    assert!([19, 23, 26].contains(&text.len()), "{text}");
    assert_eq!(Some("T"), text.get(10..11), "{text}");
}

#[tokio::test]
async fn timestamps_survive_the_database_and_serde_test() {
    test_harness(async |url| {
        let tenet = Tenet::new(url).await;
        let created = tenet.create_tenant("a".to_string()).await.unwrap();
        let updated = tenet
            .set_tenant_title(created.id, "b".to_string())
            .await
            .unwrap();
        let loaded = tenet.get_tenant_by_id(created.id).await.unwrap();

        assert_eq!(created.created_at, loaded.created_at);
        assert_eq!(None, created.updated_at);
        assert_eq!(updated.updated_at, loaded.updated_at);
        let updated_at = loaded.updated_at.expect("updated_at not set");

        let json = serde_json::to_value(&loaded).unwrap();
        assert_format(&json, "created_at", created.created_at);
        assert_format(&json, "updated_at", updated_at);
        assert_eq!(
            Value::Null,
            serde_json::to_value(&created).unwrap()["updated_at"]
        );

        let parsed: crate::Tenant = serde_json::from_value(json).unwrap();
        assert_eq!(loaded.created_at, parsed.created_at);
        assert_eq!(loaded.updated_at, parsed.updated_at);
    })
    .await;
}
