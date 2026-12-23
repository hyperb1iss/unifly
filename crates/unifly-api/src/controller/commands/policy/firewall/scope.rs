//! The IP versions and protocols a policy matches, as its
//! `ipProtocolScope`.

use serde_json::{Value, json};

use crate::core_error::CoreError;

fn refused(message: impl Into<String>) -> CoreError {
    CoreError::ValidationFailed {
        message: message.into(),
    }
}

fn ip_version(value: &str) -> Result<&str, CoreError> {
    match value {
        "IPV4_ONLY" | "IPV4" => Ok("IPV4"),
        "IPV6_ONLY" | "IPV6" => Ok("IPV6"),
        "IPV4_AND_IPV6" => Ok("IPV4_AND_IPV6"),
        _ => Err(refused(
            "firewall IP version must be IPV4, IPV6 or IPV4_AND_IPV6",
        )),
    }
}

/// `current`, a policy's scope as fetched, with the named parts changed.
/// The rest goes back untouched: a policy whose protocol filter got lost
/// on the way would match every protocol.
pub(super) fn ip_protocol_scope(
    current: Option<Value>,
    version: Option<&str>,
    protocol: Option<&str>,
) -> Result<Value, CoreError> {
    let mut scope = match current {
        Some(Value::Object(scope)) => scope,
        _ => serde_json::Map::new(),
    };
    if let Some(version) = version {
        scope.insert("ipVersion".into(), json!(ip_version(version)?));
    }
    let version = scope
        .entry("ipVersion")
        .or_insert_with(|| json!("IPV4_AND_IPV6"))
        .as_str()
        .unwrap_or_default()
        .to_owned();
    if let Some(protocol) = protocol {
        match protocol_filter(protocol, &version)? {
            Some(filter) => scope.insert("protocolFilter".into(), filter),
            None => scope.remove("protocolFilter"),
        };
    }
    Ok(Value::Object(scope))
}

/// The filter for a protocol by name or number, or `None` for all of them.
fn protocol_filter(protocol: &str, ip_version: &str) -> Result<Option<Value>, CoreError> {
    let name = protocol
        .trim()
        .to_ascii_uppercase()
        .replace(['-', '/', ' '], "_");
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        let number: u8 = name
            .parse()
            .map_err(|_| refused(format!("{protocol} is not a protocol number, 0 to 255")))?;
        return Ok(Some(json!({
            "type": "PROTOCOL_NUMBER", "protocolNumber": number, "matchOpposite": false,
        })));
    }
    match name.as_str() {
        "ANY" | "ALL" => return Ok(None),
        "TCP_UDP" => {
            return Ok(Some(
                json!({ "type": "PRESET", "preset": { "name": "TCP_UDP" } }),
            ));
        }
        "ICMP" if ip_version != "IPV4" => {
            return Err(refused(
                "protocol icmp is IPv4 only, so the policy's IP version must be IPV4",
            ));
        }
        "ICMPV6" if ip_version != "IPV6" => {
            return Err(refused(
                "protocol icmpv6 is IPv6 only, so the policy's IP version must be IPV6",
            ));
        }
        _ => {}
    }
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(refused(format!(
            "{protocol:?} is not a protocol: name one, such as tcp, udp, tcp_udp or icmp, \
             give its number, or use any"
        )));
    }
    Ok(Some(json!({
        "type": "NAMED_PROTOCOL", "protocol": { "name": name }, "matchOpposite": false,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_protocol_becomes_the_filter_the_controller_takes() {
        let filter = |protocol, version| {
            ip_protocol_scope(None, Some(version), Some(protocol))
                .map(|scope| scope["protocolFilter"].clone())
        };
        assert_eq!(
            filter("tcp", "IPV4_AND_IPV6").expect("tcp"),
            json!({ "type": "NAMED_PROTOCOL", "protocol": { "name": "TCP" },
                "matchOpposite": false })
        );
        for spelling in ["tcp_udp", "TCP/UDP", "tcp-udp"] {
            assert_eq!(
                filter(spelling, "IPV4").expect("preset"),
                json!({ "type": "PRESET", "preset": { "name": "TCP_UDP" } })
            );
        }
        assert_eq!(
            filter("47", "IPV4").expect("number"),
            json!({ "type": "PROTOCOL_NUMBER", "protocolNumber": 47, "matchOpposite": false })
        );
        assert_eq!(filter("any", "IPV4").expect("any"), Value::Null);
        assert_eq!(
            filter("icmp", "IPV4").expect("icmp")["protocol"]["name"],
            "ICMP"
        );
        for (protocol, version) in [
            ("icmp", "IPV4_AND_IPV6"),
            ("icmpv6", "IPV4"),
            ("256", "IPV4"),
            ("", "IPV4"),
            ("tcp,udp", "IPV4"),
        ] {
            assert!(filter(protocol, version).is_err(), "{protocol} {version}");
        }
    }

    #[test]
    fn a_change_keeps_the_rest_of_the_scope() {
        let udp = json!({ "type": "NAMED_PROTOCOL", "protocol": { "name": "UDP" },
            "matchOpposite": true });
        let fetched = || Some(json!({ "ipVersion": "IPV4", "protocolFilter": udp }));

        let scope = ip_protocol_scope(fetched(), None, None).expect("unchanged");
        assert_eq!(Some(scope), fetched());
        let scope = ip_protocol_scope(fetched(), Some("IPV6"), None).expect("version");
        assert_eq!(scope, json!({ "ipVersion": "IPV6", "protocolFilter": udp }));
        let scope = ip_protocol_scope(fetched(), None, Some("any")).expect("any");
        assert_eq!(scope, json!({ "ipVersion": "IPV4" }));
        let scope = ip_protocol_scope(None, None, None).expect("no scope");
        assert_eq!(scope, json!({ "ipVersion": "IPV4_AND_IPV6" }));
    }
}
