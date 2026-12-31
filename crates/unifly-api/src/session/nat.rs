// NAT policy operations via v2 API
//
// The Integration API does not expose NAT write endpoints on many
// controller versions. The v2 API (`/v2/api/site/{site}/nat`) provides
// full CRUD and is used here instead.

use serde_json::Value;
use tracing::debug;

use super::SessionClient;
use crate::error::Error;

impl SessionClient {
    /// List all NAT rules via the v2 API.
    ///
    /// `GET /v2/api/site/{site}/nat`
    ///
    /// Any 200 body other than a JSON array (UniFi OS can wrap errors in a
    /// 200) is an error, never an empty rule list: callers treat an empty
    /// list as "the controller has no NAT rules".
    pub async fn list_nat_rules(&self) -> Result<Vec<Value>, Error> {
        let url = self.site_url_v2("nat");
        debug!("listing NAT rules (v2)");
        match self.get_raw(url).await? {
            Value::Array(rules) => Ok(rules),
            other => Err(Error::Deserialization {
                message: "expected a JSON array of NAT rules".into(),
                body: other.to_string().into(),
            }),
        }
    }

    /// Create a NAT rule via the v2 API.
    ///
    /// `POST /v2/api/site/{site}/nat`
    pub async fn create_nat_rule(&self, body: &Value) -> Result<Value, Error> {
        let path = format!("v2/api/site/{}/nat", self.site());
        debug!("creating NAT rule (v2)");
        self.raw_post(&path, body).await
    }

    /// Update a NAT rule via the v2 API.
    ///
    /// `PUT /v2/api/site/{site}/nat/{rule_id}`
    pub async fn update_nat_rule(&self, rule_id: &str, body: &Value) -> Result<Value, Error> {
        let path = format!("v2/api/site/{}/nat/{rule_id}", self.site());
        debug!(rule_id, "updating NAT rule (v2)");
        self.raw_put(&path, body).await
    }

    /// Delete a NAT rule via the v2 API.
    ///
    /// `DELETE /v2/api/site/{site}/nat/{rule_id}`
    pub async fn delete_nat_rule(&self, rule_id: &str) -> Result<(), Error> {
        let path = format!("v2/api/site/{}/nat/{rule_id}", self.site());
        debug!(rule_id, "deleting NAT rule (v2)");
        self.raw_delete(&path).await
    }
}

/// A classic forwarding rule. Keep controller-specific restrictions in the
/// structured output too, including address groups and WAN selectors.
#[derive(Debug, serde::Deserialize, serde::Serialize)]
pub struct PortForward {
    #[serde(alias = "_id")]
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub enabled: bool,
    pub proto: String,
    pub dst_port: String,
    pub fwd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fwd_port: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pfwd_interface: Option<String>,
    #[serde(flatten)]
    pub fields: serde_json::Map<String, Value>,
}

const FORWARDS: &str = "rest/portforward";

impl SessionClient {
    /// Classic forwarding rules live outside the v2 NAT collection.
    pub async fn list_port_forwards(&self) -> Result<Vec<Value>, Error> {
        self.get(self.site_url(FORWARDS)).await
    }

    pub async fn create_port_forward(&self, body: &Value) -> Result<Vec<Value>, Error> {
        self.post(self.site_url(FORWARDS), body).await
    }

    fn port_forward_url(&self, id: &str) -> Result<url::Url, Error> {
        if id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(Error::SessionApi {
                message: "expected a port forward ID".into(),
            });
        }
        Ok(self.site_url(&format!("{FORWARDS}/{id}")))
    }

    pub async fn update_port_forward(&self, id: &str, body: &Value) -> Result<Vec<Value>, Error> {
        self.put(self.port_forward_url(id)?, body).await
    }

    pub async fn delete_port_forward(&self, id: &str) -> Result<(), Error> {
        self.delete::<Value>(self.port_forward_url(id)?).await?;
        Ok(())
    }
}
