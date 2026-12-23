// Session API client modules
//
// Hand-written client for the UniFi controller's session (non-OpenAPI) endpoints.
// Covers stat/, cmd/, rest/, and system-level operations wrapped in the
// standard `{ meta: { rc, msg }, data: [...] }` envelope.

pub mod auth;
pub mod client;
pub mod clients;
pub mod critical_alerts;
pub mod devices;
pub mod events;
pub mod firewallgroup;
pub mod models;
pub mod nat;
pub mod networkconf;
pub mod session_cache;
pub mod sites;
pub mod stats;
pub mod system;
pub mod system_log;
pub mod totp;
pub mod vpn;
pub mod wifi;
pub mod wireguard;

pub use client::{ReauthCredentials, SessionAuth, SessionClient};
pub use totp::TotpProvider;

use serde_json::Value;

use crate::error::Error;

/// The rows of a v2 list. Anything else is an answer this client cannot
/// read, which is not the same as an empty list.
fn expect_list(value: Value, what: &str) -> Result<Vec<Value>, Error> {
    match value {
        Value::Array(rows) => Ok(rows),
        Value::Null => Ok(Vec::new()),
        other => Err(Error::Deserialization {
            message: format!("{what}: the controller did not answer with a list"),
            body: other.to_string().into(),
        }),
    }
}
