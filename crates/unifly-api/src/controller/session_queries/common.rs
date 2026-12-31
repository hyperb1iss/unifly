use crate::{CoreError, Error};

/// Controllers can echo private configuration in refusal messages and
/// non-JSON bodies, including responses with a successful HTTP status.
pub(super) fn private_error(err: Error) -> CoreError {
    match err {
        Error::SessionApi { .. } => CoreError::OperationFailed {
            message: "controller rejected the request. Check permissions and supplied fields"
                .into(),
        },
        Error::Deserialization { .. } => CoreError::OperationFailed {
            message: "controller returned an unreadable response. Check settings before retrying"
                .into(),
        },
        Error::Authentication { .. } => CoreError::AuthenticationFailed {
            message: "controller rejected credentials".into(),
        },
        other => other.into(),
    }
}

/// A failed verification request can include credentials in its response.
/// Report the accepted write without quoting that response or inviting replay.
pub(super) fn unverified_write(inspect: &str) -> CoreError {
    CoreError::OperationFailed {
        message: format!(
            "controller accepted the write but readback failed. Run `unifly {inspect}` with the same profile, controller and site before retrying."
        ),
    }
}

/// A single nonempty resource ID safe to append as a URL path segment.
pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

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
    let key = key.replace(['_', '-'], "");
    [
        "apikey",
        "credential",
        "private",
        "password",
        "passphrase",
        "secret",
        "token",
        "sdnsstamp",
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
mod tests;
