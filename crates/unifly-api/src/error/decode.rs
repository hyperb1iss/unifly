//! What an error may say about a controller's answer. Answers carry
//! passwords, keys, and voucher codes, and errors end up in logs.

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::Error;
use crate::controller::session_queries::common::redact_sensitive_value;

/// The most of an answer an error message quotes, in characters.
const PREVIEW_CHARS: usize = 200;

impl Error {
    /// An answer this client could not read. The message names the fields
    /// it holds and their types, never their values.
    pub(crate) fn undecodable(error: &serde_json::Error, body: &[u8]) -> Self {
        let held = match serde_json::from_slice::<Value>(body) {
            Ok(value) => clipped(&outline(&value).to_string()),
            Err(_) => text_preview(body),
        };
        Self::Deserialization {
            message: format!("{} (body preview: {held:?})", decode_reason(error)),
            body: String::from_utf8_lossy(body).into_owned().into(),
        }
    }
}

/// Why decoding failed. Serde quotes the value it did not expect, and this
/// leaves it out. A message of a shape not listed here may quote one too.
fn decode_reason(error: &serde_json::Error) -> String {
    let message = error.to_string();
    let names_only = ["missing field ", "unknown field ", "duplicate field "];
    if !error.is_data() || names_only.iter().any(|start| message.starts_with(start)) {
        return message;
    }
    let found = if let Some(found) = message
        .strip_prefix("invalid type: ")
        .or_else(|| message.strip_prefix("invalid value: "))
    {
        found.split([' ', ',']).next().unwrap_or_default()
    } else {
        "value"
    };
    let expected = message.rfind(", expected ").map_or("", |at| &message[at..]);
    format!("unexpected {found}{expected}")
}

/// Decode one record of an answer. The reason for a failure names the field.
pub(crate) fn from_record<T: DeserializeOwned>(record: &Value) -> Result<T, String> {
    serde_path_to_error::deserialize(record).map_err(|error| {
        let reason = decode_reason(error.inner());
        match error.path().to_string().as_str() {
            "." => reason,
            field => format!("`{field}`: {reason}"),
        }
    })
}

/// The start of a failed request's answer, with the fields that hold a
/// secret masked.
pub(crate) fn body_preview(body: &[u8]) -> String {
    serde_json::from_slice::<Value>(body).map_or_else(
        |_| text_preview(body),
        |value| clipped(&redact_sensitive_value(&value).to_string()),
    )
}

/// The start of an answer that is not JSON, such as a login page. JSON that
/// was cut off could end inside any value, so none of it is quoted.
fn text_preview(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    if text.trim_start().starts_with(['{', '[']) {
        return "JSON that was cut off".into();
    }
    clipped(text.split("-----BEGIN").next().unwrap_or_default())
}

fn clipped(text: &str) -> String {
    text.chars().take(PREVIEW_CHARS).collect()
}

/// `value` with every value replaced by its type, and one item per list.
fn outline(value: &Value) -> Value {
    match value {
        Value::Object(fields) => fields
            .iter()
            .map(|(name, field)| (name.clone(), outline(field)))
            .collect(),
        Value::Array(items) => items.first().map(outline).into_iter().collect(),
        Value::String(_) => json!("string"),
        Value::Number(_) => json!("number"),
        Value::Bool(_) => json!("boolean"),
        Value::Null => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;
    use serde_json::json;

    use super::{PREVIEW_CHARS, body_preview, from_record};
    use crate::error::Error;

    #[derive(Debug, Deserialize)]
    struct Voucher {
        #[allow(dead_code)]
        code: u64,
        #[allow(dead_code)]
        name: String,
    }

    fn failure(body: &str) -> String {
        let error = serde_json::from_str::<Voucher>(body).expect_err("does not decode");
        Error::undecodable(&error, body.as_bytes()).to_string()
    }

    #[test]
    fn an_undecodable_answer_is_described_without_its_values() {
        let wrong_type = failure(r#"{"code":"4861409510","name":"Crew"}"#);
        assert!(
            wrong_type.contains("unexpected string, expected u64"),
            "{wrong_type}"
        );
        let missing = failure(r#"{"code":4861409510,"note":null,"used":[true,false]}"#);
        assert!(missing.contains("missing field `name`"), "{missing}");
        for held in ["code", "note", "used", "boolean"] {
            assert!(missing.contains(held), "{missing}");
        }
        let cut_off = failure(r#"{"code":4861409510,"name":"Cr"#);
        for message in [wrong_type, missing, cut_off] {
            assert!(!message.contains("4861409510"), "{message}");
            assert!(!message.contains("Cr"), "{message}");
        }
    }

    #[test]
    fn a_debug_print_of_the_error_leaves_the_answer_out() {
        let body = r#"{"code":"4861409510"}"#;
        let error = serde_json::from_str::<Voucher>(body).expect_err("does not decode");
        let printed = format!("{:?}", Error::undecodable(&error, body.as_bytes()));
        assert!(!printed.contains("4861409510"), "{printed}");
    }

    #[test]
    fn a_record_that_does_not_decode_names_the_field_and_not_the_value() {
        #[derive(Debug, Deserialize)]
        #[serde(rename_all = "lowercase")]
        enum State {
            Used,
        }
        #[derive(Debug, Deserialize)]
        struct Holder {
            #[allow(dead_code)]
            vouchers: Vec<Voucher>,
            #[allow(dead_code)]
            state: State,
        }
        let voucher = json!({"code": "4861409510", "name": "Crew"});
        let reason = from_record::<Holder>(&json!({"vouchers": [voucher], "state": "used"}))
            .expect_err("a code is a number here");
        assert_eq!(
            reason,
            "`vouchers[0].code`: unexpected string, expected u64"
        );

        let reason = from_record::<Holder>(&json!({"vouchers": [], "state": "4861409510"}))
            .expect_err("not a state");
        assert_eq!(reason, "`state`: unexpected value, expected `used`");
        let State::Used = from_record(&json!("used")).expect("a state");
    }

    #[test]
    fn a_failed_request_is_quoted_without_its_secrets() {
        let refusal = r#"{"message":"Port in use","x_ca_key":"live","port":1194}"#;
        let preview = body_preview(refusal.as_bytes());
        assert!(preview.contains("Port in use"), "{preview}");
        assert!(!preview.contains("live"), "{preview}");

        assert_eq!(body_preview(b"key: -----BEGIN KEY-----"), "key: ");
        let page = "The private network refused this token";
        assert_eq!(body_preview(page.as_bytes()), page);
        let long = "\u{e9}".repeat(PREVIEW_CHARS * 2);
        assert_eq!(body_preview(long.as_bytes()).chars().count(), PREVIEW_CHARS);
    }
}
