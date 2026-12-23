//! What a policy's protocol filter and schedule say, in words. Both are
//! limits: a policy without one matches every protocol, at all times, so
//! one this library does not know is named rather than left out.

use serde_json::Value;

/// The protocol a policy is limited to, or `None` when it matches all.
pub(super) fn protocol_summary(scope: Option<&Value>) -> Option<String> {
    let filter = scope?.get("protocolFilter").filter(|f| !f.is_null())?;
    let kind = text(filter, "type").unwrap_or("no type");
    let protocol = match kind {
        "NAMED_PROTOCOL" => filter.get("protocol").and_then(named_protocol),
        "PROTOCOL_NUMBER" => filter
            .get("protocolNumber")
            .and_then(Value::as_u64)
            .map(|number| format!("Protocol {number}")),
        "PRESET" => filter
            .get("preset")
            .and_then(|preset| text(preset, "name"))
            .map(|name| name.replace("TCP_UDP", "TCP/UDP")),
        _ => None,
    };
    let protocol = protocol.unwrap_or_else(|| format!("Unrecognized ({kind})"));
    let opposite = filter.get("matchOpposite").and_then(Value::as_bool) == Some(true);
    Some(if opposite {
        format!("NOT {protocol}")
    } else {
        protocol
    })
}

fn named_protocol(protocol: &Value) -> Option<String> {
    let name = text(protocol, "name")?;
    Some(text(protocol, "typenameFilter").map_or_else(
        || name.to_owned(),
        |kind| format!("{name} {}", kind.to_lowercase().replace('_', " ")),
    ))
}

/// When a policy applies, or `None` when it always does.
pub(super) fn schedule_summary(schedule: Option<&Value>) -> Option<String> {
    let schedule = schedule.filter(|s| !s.is_null())?;
    let mode = text(schedule, "mode").unwrap_or("no mode");
    let days = match mode {
        "EVERY_DAY" => Some("Every day".to_owned()),
        "EVERY_WEEK" | "CUSTOM" => schedule.get("repeatOnDays").and_then(day_names),
        "ONE_TIME_ONLY" => text(schedule, "date").map(ToOwned::to_owned),
        _ => None,
    };
    let mut parts = vec![days.unwrap_or_else(|| format!("Unrecognized ({mode})"))];
    if let Some(time) = schedule.get("timeFilter")
        && let (Some(start), Some(stop)) = (text(time, "startTime"), text(time, "stopTime"))
    {
        parts.push(format!("{start}-{stop}"));
    }
    if let (Some(start), Some(stop)) = (text(schedule, "startDate"), text(schedule, "stopDate")) {
        parts.push(format!("from {start} to {stop}"));
    }
    Some(parts.join(" "))
}

fn day_names(days: &Value) -> Option<String> {
    const WEEK: [(&str, &str); 7] = [
        ("MONDAY", "Mon"),
        ("TUESDAY", "Tue"),
        ("WEDNESDAY", "Wed"),
        ("THURSDAY", "Thu"),
        ("FRIDAY", "Fri"),
        ("SATURDAY", "Sat"),
        ("SUNDAY", "Sun"),
    ];
    let named: Vec<&str> = days.as_array()?.iter().filter_map(Value::as_str).collect();
    let on = WEEK.map(|(day, _)| named.contains(&day));
    match on {
        [false, false, false, false, false, false, false] => None,
        [true, true, true, true, true, true, true] => Some("Every day".into()),
        [true, true, true, true, true, false, false] => Some("Weekdays".into()),
        [false, false, false, false, false, true, true] => Some("Weekends".into()),
        _ => Some(
            WEEK.iter()
                .zip(on)
                .filter_map(|((_, short), on)| on.then_some(*short))
                .collect::<Vec<_>>()
                .join(", "),
        ),
    }
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_protocol_filter_is_named() {
        let named = |filter: Value| {
            protocol_summary(Some(
                &json!({ "ipVersion": "IPV4", "protocolFilter": filter }),
            ))
        };
        let tcp = json!({ "type": "NAMED_PROTOCOL", "protocol": { "name": "TCP" },
            "matchOpposite": false });
        assert_eq!(named(tcp).as_deref(), Some("TCP"));
        let not_udp = json!({ "type": "NAMED_PROTOCOL", "protocol": { "name": "UDP" },
            "matchOpposite": true });
        assert_eq!(named(not_udp).as_deref(), Some("NOT UDP"));
        let ping = json!({ "type": "NAMED_PROTOCOL", "matchOpposite": false,
            "protocol": { "name": "ICMP", "typenameFilter": "ECHO_REQUEST" } });
        assert_eq!(named(ping).as_deref(), Some("ICMP echo request"));
        let number =
            json!({ "type": "PROTOCOL_NUMBER", "protocolNumber": 47, "matchOpposite": false });
        assert_eq!(named(number).as_deref(), Some("Protocol 47"));
        let preset = json!({ "type": "PRESET", "preset": { "name": "TCP_UDP" } });
        assert_eq!(named(preset).as_deref(), Some("TCP/UDP"));
        // Not `None`, which means every protocol.
        let newer = json!({ "type": "PROTOCOL_LIST", "protocols": ["TCP"] });
        assert_eq!(
            named(newer).as_deref(),
            Some("Unrecognized (PROTOCOL_LIST)")
        );

        assert_eq!(named(Value::Null), None);
        assert_eq!(
            protocol_summary(Some(&json!({ "ipVersion": "IPV4" }))),
            None
        );
        assert_eq!(protocol_summary(None), None);
    }

    /// The controller's own list of filter and schedule kinds, so a new one
    /// in the pinned spec fails here before it reads as unrecognized.
    #[test]
    fn every_kind_in_the_spec_is_recognized() {
        let spec: Value =
            serde_json::from_str(include_str!("../../../openapi/11.1.61.json")).expect("spec");
        let kinds = |schema: &str| -> Vec<String> {
            spec["components"]["schemas"][schema]["discriminator"]["mapping"]
                .as_object()
                .expect("discriminator mapping")
                .keys()
                .cloned()
                .collect()
        };
        for kind in kinds("Firewall policy IPv4 and IPv6 protocol") {
            let summary = protocol_summary(Some(&json!({ "protocolFilter": {
                "type": kind, "protocol": { "name": "TCP" }, "protocolNumber": 6,
                "preset": { "name": "TCP_UDP" }, "matchOpposite": false,
            } })))
            .expect("a filter is a limit");
            assert!(!summary.starts_with("Unrecognized"), "{summary}");
        }
        for mode in kinds("Firewall schedule") {
            let summary = schedule_summary(Some(&json!({
                "mode": mode, "repeatOnDays": ["MONDAY"], "date": "2026-12-31",
            })))
            .expect("a schedule is a limit");
            assert!(!summary.starts_with("Unrecognized"), "{summary}");
        }
    }

    #[test]
    fn a_schedule_is_spelled_out() {
        let said = |schedule: Value| schedule_summary(Some(&schedule));
        let hours = json!({ "startTime": "09:00", "stopTime": "17:00" });
        assert_eq!(
            said(json!({ "mode": "EVERY_DAY", "timeFilter": hours })).as_deref(),
            Some("Every day 09:00-17:00")
        );
        assert_eq!(
            said(
                json!({ "mode": "EVERY_WEEK", "timeFilter": hours, "repeatOnDays":
                ["FRIDAY", "MONDAY", "TUESDAY", "WEDNESDAY", "THURSDAY"] })
            )
            .as_deref(),
            Some("Weekdays 09:00-17:00")
        );
        assert_eq!(
            said(json!({ "mode": "EVERY_WEEK", "repeatOnDays": ["SUNDAY", "TUESDAY"] })).as_deref(),
            Some("Tue, Sun")
        );
        assert_eq!(
            said(json!({ "mode": "ONE_TIME_ONLY", "date": "2026-12-31", "timeFilter": hours }))
                .as_deref(),
            Some("2026-12-31 09:00-17:00")
        );
        assert_eq!(
            said(
                json!({ "mode": "CUSTOM", "repeatOnDays": ["SATURDAY", "SUNDAY"],
                "startDate": "2026-12-01", "stopDate": "2026-12-31" })
            )
            .as_deref(),
            Some("Weekends from 2026-12-01 to 2026-12-31")
        );
        assert_eq!(
            said(json!({ "mode": "LUNAR" })).as_deref(),
            Some("Unrecognized (LUNAR)")
        );
        assert_eq!(said(Value::Null), None);
        assert_eq!(schedule_summary(None), None);
    }
}
