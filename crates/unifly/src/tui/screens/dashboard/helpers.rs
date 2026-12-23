use std::net::IpAddr;

use unifly_api::{Client, Device};

/// What a device is called: its name, else its model.
pub(super) fn device_name(device: &Device) -> &str {
    device
        .name
        .as_deref()
        .or(device.model.as_deref())
        .unwrap_or("Unnamed device")
}

/// What a client is called: its name, else its hostname.
pub(super) fn client_name(client: &Client) -> &str {
    client
        .name
        .as_deref()
        .or(client.hostname.as_deref())
        .unwrap_or("unknown")
}

/// How long ago, from seconds: "now", "4m", "5h", "3d".
pub(super) fn age_text(secs: i64) -> String {
    match secs {
        ..60 => "now".into(),
        60..3_600 => format!("{}m", secs / 60),
        3_600..86_400 => format!("{}h", secs / 3_600),
        _ => format!("{}d", secs / 86_400),
    }
}

pub(super) fn parse_ipv6_from_text(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if let Ok(ip) = trimmed.parse::<IpAddr>()
        && ip.is_ipv6()
    {
        return Some(ip.to_string());
    }

    for token in trimmed.split([',', ';', ' ', '\t', '\n']) {
        let cleaned = token.trim_matches(|c: char| matches!(c, '[' | ']' | '(' | ')' | '"' | '\''));
        if cleaned.is_empty() {
            continue;
        }
        if let Ok(ip) = cleaned.parse::<IpAddr>()
            && ip.is_ipv6()
        {
            return Some(ip.to_string());
        }
        if let Some((_, candidate)) = cleaned.split_once('=')
            && let Ok(ip) = candidate.trim().parse::<IpAddr>()
            && ip.is_ipv6()
        {
            return Some(ip.to_string());
        }
    }

    None
}

pub(super) fn parse_ipv6_from_value(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(s) => parse_ipv6_from_text(s),
        serde_json::Value::Array(items) => items.iter().find_map(parse_ipv6_from_value),
        serde_json::Value::Object(obj) => {
            const PRIORITY_KEYS: &[&str] = &[
                "wan_ip6",
                "wan_ip6s",
                "wan_ipv6",
                "ip6",
                "ip6Address",
                "ip6_address",
                "ipv6",
                "ipv6Address",
                "ipv6_address",
                "address",
                "ipAddress",
                "ip_address",
                "ip",
                "value",
            ];

            for key in PRIORITY_KEYS {
                if let Some(ipv6) = obj.get(*key).and_then(parse_ipv6_from_value) {
                    return Some(ipv6);
                }
            }

            obj.values().find_map(parse_ipv6_from_value)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ipv6_from_text_tokens() {
        assert_eq!(
            parse_ipv6_from_text("wan=fe80::1, backup=2001:db8::2"),
            Some("fe80::1".into())
        );
    }

    #[test]
    fn parses_ipv6_from_nested_json() {
        let value = serde_json::json!({
            "outer": {
                "ip6Address": "2001:db8::42"
            }
        });

        assert_eq!(parse_ipv6_from_value(&value), Some("2001:db8::42".into()));
    }
}
