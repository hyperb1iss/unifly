use serde_json::Value;

use super::common::redact_sensitive_value;
use crate::controller::support::require_session;
use crate::{Controller, CoreError};

fn invalid_response(expected: &str) -> CoreError {
    CoreError::Api {
        message: format!("Expected an array of {expected} from content filtering"),
        code: None,
        status: None,
    }
}

impl Controller {
    async fn content_filtering(&self, path: &str) -> Result<Value, CoreError> {
        let session = self.inner.session_client.lock().await.clone();
        let session = require_session(session.as_ref())?;
        Ok(session.get_raw(session.site_url_v2(path)).await?)
    }

    /// Site content filters, preserving controller-specific fields and masking credentials.
    pub async fn list_content_filters(&self) -> Result<Vec<Value>, CoreError> {
        let response = self.content_filtering("content-filtering").await?;
        let rules = response
            .as_array()
            .ok_or_else(|| invalid_response("filter objects"))?;
        rules
            .iter()
            .map(|rule| {
                if rule
                    .as_object()
                    .is_some_and(|o| !o.is_empty() && !o.contains_key("error"))
                {
                    Ok(redact_sensitive_value(rule))
                } else {
                    Err(invalid_response("filter objects"))
                }
            })
            .collect()
    }

    /// Category identifiers available on this controller.
    pub async fn list_content_filter_categories(&self) -> Result<Vec<String>, CoreError> {
        let response = self
            .content_filtering("content-filtering/categories")
            .await?;
        let categories: Vec<String> =
            serde_json::from_value(response).map_err(|_| invalid_response("category names"))?;
        if categories
            .iter()
            .any(|name| name.trim().is_empty() || name.contains(char::is_control))
        {
            return Err(invalid_response("category names"));
        }
        Ok(categories)
    }
}
