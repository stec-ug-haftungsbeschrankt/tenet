//! The current time and the serialized form of timestamps.
//!
//! All timestamps are civil date-times in UTC.

use jiff::{Timestamp, civil::DateTime, tz::Offset};
use serde::{Serialize, Serializer};

/// The current UTC date and time, with the precision PostgreSQL stores.
pub(crate) fn utc_now() -> DateTime {
    let now = Offset::UTC.to_datetime(Timestamp::now());
    let nanos = now.subsec_nanosecond() / 1000 * 1000;
    // In range, as it only drops digits of a valid value.
    now.with().subsec_nanosecond(nanos).build().unwrap_or(now)
}

/// Writes a timestamp as versions before 0.5.0 did: the fraction of a second
/// has 0, 3, 6 or 9 digits. Jiff on its own drops all trailing zeros.
fn format(value: &DateTime) -> String {
    let fraction = match value.subsec_nanosecond() {
        0 => String::new(),
        n if n % 1_000_000 == 0 => format!(".{:03}", n / 1_000_000),
        n if n % 1_000 == 0 => format!(".{:06}", n / 1_000),
        n => format!(".{n:09}"),
    };
    format!("{}{fraction}", value.strftime("%Y-%m-%dT%H:%M:%S"))
}

/// For `#[serde(serialize_with)]`.
pub(crate) fn serialize<S: Serializer>(value: &DateTime, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&format(value))
}

/// For `#[serde(serialize_with)]` on optional timestamps.
pub(crate) fn serialize_option<S: Serializer>(
    value: &Option<DateTime>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    value.as_ref().map(format).serialize(serializer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_serialized_format() {
        for text in [
            "2026-01-02T03:04:05",
            "2026-01-02T03:04:05.100",
            "2026-01-02T03:04:05.123400",
            "2026-01-02T03:04:05.000001",
            "2026-01-02T03:04:05.000000001",
        ] {
            let value: DateTime = text.parse().unwrap();
            assert_eq!(text, format(&value));
        }
    }

    #[test]
    fn now_has_no_more_than_microseconds() {
        assert_eq!(0, utc_now().subsec_nanosecond() % 1000);
    }
}
