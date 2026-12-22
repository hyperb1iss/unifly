use super::common::REDACTED;
use crate::core_error::CoreError;

/// What the CLI's tables print in place of a secret.
const MASKED: &str = "***";

/// Refuse a write that carries a redacted read back to the controller,
/// where the placeholder would replace the live secret.
pub(crate) fn ensure_unredacted(body: &serde_json::Value) -> Result<(), CoreError> {
    let Some(field) = redacted_field(body, "") else {
        return Ok(());
    };
    Err(CoreError::ValidationFailed {
        message: format!(
            "{field} holds a placeholder for a hidden secret; leave the field out or set its \
             real value"
        ),
    })
}

/// The path of the first placeholder under `value`.
fn redacted_field(value: &serde_json::Value, path: &str) -> Option<String> {
    match value {
        serde_json::Value::String(text) => {
            (text == REDACTED || text == MASKED).then(|| path.to_owned())
        }
        serde_json::Value::Object(map) => map.iter().find_map(|(key, field)| {
            let child = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            redacted_field(field, &child)
        }),
        serde_json::Value::Array(items) => items
            .iter()
            .enumerate()
            .find_map(|(index, item)| redacted_field(item, &format!("{path}[{index}]"))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::common::redact_sensitive_value;
    use super::ensure_unredacted;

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
}
