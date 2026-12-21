//! UTC timestamps with fractional digits grouped by milliseconds, microseconds
//! or nanoseconds so CLI and API output keep the same precision.

use jiff::Timestamp;
use serde::{Serialize, Serializer};

/// Parse RFC 3339 with required seconds and a numeric offset or Z.
/// Jiff also accepts abbreviated times, named zones and offsets over 24 hours.
pub fn parse_rfc3339(raw: &str) -> Option<Timestamp> {
    const SECONDS_LEN: usize = "2000-01-01T00:00:00".len();
    let (clock, zone) = raw.split_at(raw.rfind(['Z', 'z', '+', '-'])?);
    match zone.as_bytes() {
        [b'Z' | b'z'] => {}
        [b'+' | b'-', _, _, b':', _, _] if zone.get(1..3)?.parse::<u8>().ok()? < 24 => {}
        _ => return None,
    }
    let fraction = clock.get(SECONDS_LEN..)?;
    if !fraction.is_empty() {
        let digits = fraction.strip_prefix('.')?;
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        // RFC 3339 permits more fractional digits than Jiff can represent.
        if digits.len() > 9 {
            let truncated = clock.get(..SECONDS_LEN + 10)?;
            return format!("{truncated}{zone}").parse().ok();
        }
    }
    raw.parse().ok()
}

/// Unix milliseconds rounded down, so an instant just before the epoch
/// stays distinct from the first millisecond after it.
pub fn unix_millis(time: Timestamp) -> i64 {
    time.as_millisecond() - i64::from(time.subsec_nanosecond() % 1_000_000 < 0)
}

struct UtcText(Timestamp);

impl Serialize for UtcText {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let time = self.0;
        let nanos = time.subsec_nanosecond().unsigned_abs();
        let precision = if nanos == 0 {
            0
        } else if nanos.is_multiple_of(1_000_000) {
            3
        } else if nanos.is_multiple_of(1_000) {
            6
        } else {
            9
        };
        serializer.collect_str(&format_args!("{time:.precision$}"))
    }
}

pub fn serialize<S: Serializer>(time: &Timestamp, serializer: S) -> Result<S::Ok, S::Error> {
    UtcText(*time).serialize(serializer)
}

pub fn optional<S: Serializer>(time: &Option<Timestamp>, serializer: S) -> Result<S::Ok, S::Error> {
    time.map(UtcText).serialize(serializer)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::{DeviceStats, Event};

    #[test]
    fn timestamps_keep_utc_and_whole_precision_groups() {
        for (input, expected) in [
            ("1970-01-01T00:00:00Z", "1970-01-01T00:00:00Z"),
            ("2026-01-01T01:00:00.1+01:00", "2026-01-01T00:00:00.100Z"),
            ("2026-01-01T00:00:00.1234Z", "2026-01-01T00:00:00.123400Z"),
            (
                "1969-12-31T23:59:59.9999999Z",
                "1969-12-31T23:59:59.999999900Z",
            ),
        ] {
            let event: Event = serde_json::from_value(json!({
                "timestamp": input, "category": "Unknown", "severity": "Info",
                "event_type": "test", "message": "test"
            }))
            .expect("event");
            assert_eq!(json!(event)["timestamp"], expected);
            let stats: DeviceStats =
                serde_json::from_value(json!({"last_heartbeat": input})).expect("device stats");
            assert_eq!(json!(stats)["last_heartbeat"], expected);
            assert!(json!(stats)["next_heartbeat"].is_null());
        }
    }
}
