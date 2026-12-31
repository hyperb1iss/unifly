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

    assert_eq!(redacted["enabled"], true);
    assert_eq!(redacted["public_key"], "keep-me");
    assert_eq!(redacted["x_private_key"], "***REDACTED***");
    assert_eq!(redacted["nested"]["psk"], "***REDACTED***");
    assert_eq!(redacted["nested"]["certificatePem"], "***REDACTED***");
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
        "apiKey",
        "api_key",
        "api-key",
        "radiusCredentials",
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
