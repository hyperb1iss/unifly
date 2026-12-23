/// What a secret reads as once redacted.
pub(super) const REDACTED: &str = "***REDACTED***";

pub(crate) fn redact_sensitive_value(value: &serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => serde_json::Value::Object(
            map.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        if should_redact_field(key) {
                            serde_json::Value::String(REDACTED.into())
                        } else {
                            redact_sensitive_value(value)
                        },
                    )
                })
                .collect(),
        ),
        serde_json::Value::Array(values) => {
            serde_json::Value::Array(values.iter().map(redact_sensitive_value).collect())
        }
        _ => value.clone(),
    }
}

/// Whether a field holds a secret. The Session API marks its own with an
/// `x_` prefix (`x_ca_key`, `x_wireguard_private_key`). The rest are named
/// for what they hold, in snake or camel case, and an uploaded VPN client
/// configuration carries its private key inline.
pub(crate) fn should_redact_field(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    if key.starts_with("x_") {
        return true;
    }
    let key = key.replace('_', "");
    [
        "private",
        "password",
        "secret",
        "token",
        "psk",
        "sharedkey",
        "certificate",
        "dhkey",
    ]
    .into_iter()
    .any(|needle| key.contains(needle))
        || ["openvpnconfiguration", "configurationfile"]
            .into_iter()
            .any(|ending| key.ends_with(ending))
}

#[cfg(test)]
mod tests {
    use super::redact_sensitive_value;

    #[test]
    fn redact_sensitive_value_masks_nested_vpn_secrets() {
        let redacted = redact_sensitive_value(&serde_json::json!({
            "enabled": true,
            "public_key": "keep-me",
            "x_private_key": "secret",
            "nested": {
                "psk": "hide-me",
                "certificatePem": "hide-me-too"
            }
        }));

        assert_eq!(
            redacted.get("enabled").and_then(serde_json::Value::as_bool),
            Some(true)
        );
        assert_eq!(
            redacted
                .get("public_key")
                .and_then(serde_json::Value::as_str),
            Some("keep-me")
        );
        assert_eq!(
            redacted
                .get("x_private_key")
                .and_then(serde_json::Value::as_str),
            Some("***REDACTED***")
        );
        assert_eq!(redacted["nested"]["psk"].as_str(), Some("***REDACTED***"));
        assert_eq!(
            redacted["nested"]["certificatePem"].as_str(),
            Some("***REDACTED***")
        );
    }

    #[test]
    fn the_keys_and_configurations_of_a_vpn_record_are_masked() {
        let secrets = [
            "x_ca_key",
            "x_server_key",
            "openvpn_configuration",
            "wireguard_client_configuration_file",
            "wireguard_client_preshared_key",
            "presharedKey",
        ];
        let kept = [
            "openvpn_configuration_filename",
            "wireguard_client_configuration_filename",
            "wireguard_client_peer_public_key",
            "ipsec_key_exchange",
        ];
        let record: serde_json::Map<_, _> = secrets
            .iter()
            .chain(&kept)
            .map(|key| ((*key).to_owned(), "value".into()))
            .collect();
        let redacted = redact_sensitive_value(&serde_json::Value::Object(record));
        for key in secrets {
            assert_eq!(redacted[key], "***REDACTED***", "{key}");
        }
        for key in kept {
            assert_eq!(redacted[key], "value", "{key}");
        }
    }
}
