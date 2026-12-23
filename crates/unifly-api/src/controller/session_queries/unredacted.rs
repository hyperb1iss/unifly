use super::common::{REDACTED, should_redact_field};
use crate::core_error::CoreError;

/// What the CLI's tables print in place of a secret.
const MASKED: &str = "***";

/// Whether a value is what unifly prints instead of a secret.
fn is_placeholder(text: &str) -> bool {
    text == REDACTED || text == MASKED
}

fn refusal(field: &str) -> CoreError {
    CoreError::ValidationFailed {
        message: format!(
            "{field} holds a placeholder for a hidden secret; leave the field out or set its \
             real value"
        ),
    }
}

/// Refuse a write that carries a redacted read back to the controller,
/// where the placeholder would replace the live secret. Only fields that
/// reads redact are checked: anything else may be called `***`.
pub(crate) fn ensure_unredacted(body: &serde_json::Value) -> Result<(), CoreError> {
    redacted_field(body, "", false).map_or(Ok(()), |field| Err(refusal(&field)))
}

/// Refuse a passphrase or key that is a placeholder for the real one.
pub(crate) fn ensure_real_secret(field: &str, secret: Option<&str>) -> Result<(), CoreError> {
    if secret.is_some_and(is_placeholder) {
        return Err(refusal(field));
    }
    Ok(())
}

/// The path of the first placeholder under `value`.
fn redacted_field(value: &serde_json::Value, path: &str, secret: bool) -> Option<String> {
    match value {
        serde_json::Value::String(text) => {
            (secret && is_placeholder(text)).then(|| path.to_owned())
        }
        serde_json::Value::Object(map) => map.iter().find_map(|(key, field)| {
            let child = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            redacted_field(field, &child, secret || should_redact_field(key))
        }),
        serde_json::Value::Array(items) => items
            .iter()
            .enumerate()
            .find_map(|(index, item)| redacted_field(item, &format!("{path}[{index}]"), secret)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::common::redact_sensitive_value;
    use super::{ensure_real_secret, ensure_unredacted};

    #[test]
    fn a_redacted_read_is_refused_as_a_write_and_names_the_field() {
        let read = redact_sensitive_value(&serde_json::json!({
            "enabled": true,
            "servers": [{ "ip": "192.0.2.5", "x_shared_secret": "live" }]
        }));
        let error = ensure_unredacted(&read).expect_err("placeholder must not be written");
        assert!(
            error.to_string().contains("servers[0].x_shared_secret"),
            "{error}"
        );

        let edited = serde_json::json!({ "enabled": true, "x_shared_secret": "rotated" });
        assert!(ensure_unredacted(&edited).is_ok());

        let pasted = serde_json::json!({ "x_password": "***" });
        assert!(ensure_unredacted(&pasted).is_err());
    }

    #[test]
    fn only_a_secret_can_be_a_placeholder() {
        let named = serde_json::json!({ "name": "***", "note": "***REDACTED***" });
        assert!(ensure_unredacted(&named).is_ok());

        assert!(ensure_real_secret("passphrase", Some("***REDACTED***")).is_err());
        assert!(ensure_real_secret("passphrase", Some("***")).is_err());
        assert!(ensure_real_secret("passphrase", Some("correct horse")).is_ok());
        assert!(ensure_real_secret("passphrase", None).is_ok());
    }
}
