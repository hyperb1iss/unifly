// Hand-crafted async HTTP client for the UniFi Network Integration API (v11.1.61).
//
// Base path: /integration/v1/
// Auth: X-API-KEY header

use std::future::Future;
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue};
use secrecy::ExposeSecret;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tracing::debug;
use url::Url;

use super::types;
use crate::Error;
use crate::error::body_preview;

mod clients;
mod devices;
mod firewall;
mod guests;
mod networks;
mod policy;
mod raw;
mod reference;
mod switching;
mod system;
mod wifi;

// ── Error response shape from the Integration API ────────────────────

#[derive(serde::Deserialize)]
struct ErrorResponse {
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    code: Option<String>,
}

/// What of an answer says no. The fields are loose, so that nothing beside
/// a refusal can hide it.
#[derive(serde::Deserialize)]
struct Refusal {
    error: Option<serde_json::Value>,
    message: Option<serde_json::Value>,
    #[serde(rename = "statusCode")]
    status_code: Option<serde_json::Value>,
    #[serde(rename = "statusName")]
    status_name: Option<serde_json::Value>,
}

/// The refusal in an answer that has a success status: the API's own error,
/// or the `{"error":{"code":N,"message":"..."}}` UniFi OS puts around some.
fn refusal(body: &str) -> Option<Error> {
    // Serde would read an array as the struct too, field by field.
    if !body.trim_start().starts_with('{') {
        return None;
    }
    let answer: Refusal = serde_json::from_str(body).ok()?;
    let wrapped = answer.error.filter(serde_json::Value::is_object);
    let (status, message) = if let Some(error) = &wrapped {
        (
            error.get("statusCode").or_else(|| error.get("code")),
            error.get("message"),
        )
    } else {
        (answer.status_code.as_ref(), answer.message.as_ref())
    };
    let status = status
        .and_then(serde_json::Value::as_u64)
        .and_then(|status| u16::try_from(status).ok());
    // The status is optional in the API's own error, its name is not a
    // field of anything else.
    let named = answer.status_name.is_some() && message.is_some();
    if wrapped.is_none() && status.map_or(!named, |status| status < 400) {
        return None;
    }
    Some(Error::Integration {
        status: status.unwrap_or(200),
        message: message
            .and_then(serde_json::Value::as_str)
            .unwrap_or("the controller refused the request")
            .to_owned(),
        code: None,
    })
}

/// The names of query parameters, for the log. A filter can hold a voucher
/// code or an address.
fn names<'a>(params: &'a [(&str, String)]) -> Vec<&'a str> {
    params.iter().map(|(name, _)| *name).collect()
}

// ── Client ───────────────────────────────────────────────────────────

/// Async client for the UniFi Integration API.
///
/// Uses API-key authentication and communicates via JSON REST endpoints
/// under `/integration/v1/`.
pub struct IntegrationClient {
    http: reqwest::Client,
    base_url: Url,
    platform: crate::ControllerPlatform,
    cloud_host_id: Option<String>,
    /// Request timeout `http` was built with, when this client built it.
    timeout: Option<Duration>,
}

impl IntegrationClient {
    // ── Constructors ─────────────────────────────────────────────────

    /// Build from an API key, transport config, and detected platform.
    ///
    /// Injects `X-API-KEY` as a default header on every request.
    /// On UniFi OS the base path is `/proxy/network/integration/`;
    /// on standalone controllers it's just `/integration/`.
    pub fn from_api_key(
        base_url: &str,
        api_key: &secrecy::SecretString,
        transport: &crate::TransportConfig,
        platform: crate::ControllerPlatform,
    ) -> Result<Self, Error> {
        let mut headers = HeaderMap::new();
        let mut key_value =
            HeaderValue::from_str(api_key.expose_secret()).map_err(|e| Error::Authentication {
                message: format!("invalid API key header value: {e}"),
            })?;
        key_value.set_sensitive(true);
        headers.insert("X-API-KEY", key_value);

        let http = transport.build_client_with_headers(headers)?;
        let base_url = Self::normalize_base_url(base_url, platform)?;
        let cloud_host_id = Self::extract_cloud_host_id(&base_url, platform);

        Ok(Self {
            http,
            base_url,
            platform,
            cloud_host_id,
            timeout: Some(transport.timeout),
        })
    }

    /// Wrap an existing `reqwest::Client` (caller manages auth headers).
    pub fn from_reqwest(
        base_url: &str,
        http: reqwest::Client,
        platform: crate::ControllerPlatform,
    ) -> Result<Self, Error> {
        let base_url = Self::normalize_base_url(base_url, platform)?;
        let cloud_host_id = Self::extract_cloud_host_id(&base_url, platform);
        Ok(Self {
            http,
            base_url,
            platform,
            cloud_host_id,
            timeout: None,
        })
    }

    /// Build the base URL with correct platform prefix + `/integration/`.
    ///
    /// UniFi OS: `https://host/proxy/network/integration/`
    /// Standalone: `https://host/integration/`
    fn normalize_base_url(raw: &str, platform: crate::ControllerPlatform) -> Result<Url, Error> {
        let mut url = Url::parse(raw)?;

        // Strip trailing slash for uniform handling
        let path = url.path().trim_end_matches('/').to_owned();

        if path.ends_with("/integration") {
            url.set_path(&format!("{path}/"));
        } else {
            let prefix = platform.integration_prefix();
            url.set_path(&format!("{path}{prefix}/"));
        }

        Ok(url)
    }

    fn extract_cloud_host_id(
        base_url: &Url,
        platform: crate::ControllerPlatform,
    ) -> Option<String> {
        if platform != crate::ControllerPlatform::Cloud {
            return None;
        }

        let mut segments = base_url.path_segments()?;
        while let Some(segment) = segments.next() {
            if segment == "consoles" {
                return segments.next().map(str::to_owned);
            }
        }

        None
    }

    fn parse_retry_after(value: &str) -> Option<u64> {
        let trimmed = value.trim();
        let numeric = trimmed.strip_suffix('s').unwrap_or(trimmed);
        if let Ok(seconds) = numeric.parse::<u64>() {
            return Some(seconds);
        }

        let (whole, fractional) = numeric.split_once('.')?;
        let whole = whole.parse::<u64>().ok()?;
        let has_fraction = fractional.chars().any(|ch| ch != '0');
        Some(whole + u64::from(has_fraction))
    }

    fn retry_after_secs(resp: &reqwest::Response) -> Option<u64> {
        resp.headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(Self::parse_retry_after)
    }

    // ── URL builder ──────────────────────────────────────────────────

    /// Join a relative path (e.g. `"v1/sites"`) onto the base URL.
    fn url(&self, path: &str) -> Url {
        // base_url always ends with `/integration/`, so joining `v1/…` works.
        self.base_url
            .join(path)
            .expect("path should be valid relative URL")
    }

    // ── HTTP verbs ───────────────────────────────────────────────────

    async fn send(&self, request: reqwest::RequestBuilder) -> Result<reqwest::Response, Error> {
        request
            .send()
            .await
            .map_err(|error| Error::from_transport(error, self.timeout))
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, Error> {
        let url = self.url(path);
        debug!("GET {url}");

        let resp = self.send(self.http.get(url)).await?;
        self.handle_response(resp).await
    }

    async fn get_with_params<T: DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, String)],
    ) -> Result<T, Error> {
        let url = self.url(path);
        debug!("GET {url} params={:?}", names(params));

        let resp = self.send(self.http.get(url).query(params)).await?;
        self.handle_response(resp).await
    }

    async fn post<T: DeserializeOwned, B: Serialize + Sync>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, Error> {
        let url = self.url(path);
        debug!("POST {url}");

        let resp = self.send(self.http.post(url).json(body)).await?;
        self.handle_response(resp).await
    }

    async fn post_no_response<B: Serialize + Sync>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<(), Error> {
        let url = self.url(path);
        debug!("POST {url}");

        let resp = self.send(self.http.post(url).json(body)).await?;
        self.handle_empty(resp).await
    }

    async fn put<T: DeserializeOwned, B: Serialize + Sync>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, Error> {
        let url = self.url(path);
        debug!("PUT {url}");

        let resp = self.send(self.http.put(url).json(body)).await?;
        self.handle_response(resp).await
    }

    async fn patch<T: DeserializeOwned, B: Serialize + Sync>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, Error> {
        let url = self.url(path);
        debug!("PATCH {url}");

        let resp = self.send(self.http.patch(url).json(body)).await?;
        self.handle_response(resp).await
    }

    async fn delete(&self, path: &str) -> Result<(), Error> {
        let url = self.url(path);
        debug!("DELETE {url}");

        let resp = self.send(self.http.delete(url)).await?;
        self.handle_empty(resp).await
    }

    async fn delete_with_response<T: DeserializeOwned>(&self, path: &str) -> Result<T, Error> {
        let url = self.url(path);
        debug!("DELETE {url}");

        let resp = self.send(self.http.delete(url)).await?;
        self.handle_response(resp).await
    }

    async fn delete_with_params<T: DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, String)],
    ) -> Result<T, Error> {
        let url = self.url(path);
        debug!("DELETE {url} params={:?}", names(params));

        let resp = self.send(self.http.delete(url).query(params)).await?;
        self.handle_response(resp).await
    }

    // ── Response handling ────────────────────────────────────────────

    async fn handle_response<T: DeserializeOwned>(
        &self,
        resp: reqwest::Response,
    ) -> Result<T, Error> {
        let body = self.accepted_body(resp).await?;
        serde_json::from_str(&body).map_err(|error| Error::undecodable(&error, body.as_bytes()))
    }

    /// The body of an answer that does not refuse, however it says so.
    async fn accepted_body(&self, resp: reqwest::Response) -> Result<String, Error> {
        let status = resp.status();
        if !status.is_success() {
            return Err(self.parse_error(status, resp).await);
        }
        let body = resp
            .text()
            .await
            .map_err(|error| Error::from_transport(error, self.timeout))?;
        refusal(&body).map_or(Ok(body), Err)
    }

    /// For a call whose answer holds nothing but whether it was refused. One
    /// that breaks off after a success status is a success.
    async fn handle_empty(&self, resp: reqwest::Response) -> Result<(), Error> {
        match self.accepted_body(resp).await {
            Err(Error::Transport(_) | Error::Timeout { .. }) | Ok(_) => Ok(()),
            Err(error) => Err(error),
        }
    }

    async fn parse_error(&self, status: reqwest::StatusCode, resp: reqwest::Response) -> Error {
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Error::InvalidApiKey;
        }

        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Error::RateLimited {
                retry_after_secs: Self::retry_after_secs(&resp).unwrap_or(5),
            };
        }

        if self.platform == crate::ControllerPlatform::Cloud {
            let host_id = self
                .cloud_host_id
                .clone()
                .unwrap_or_else(|| "<unknown>".into());

            if status == reqwest::StatusCode::FORBIDDEN {
                return Error::ConsoleAccessDenied { host_id };
            }

            if status == reqwest::StatusCode::REQUEST_TIMEOUT {
                return Error::ConsoleOffline { host_id };
            }
        }

        let raw = resp.text().await.unwrap_or_default();

        if let Ok(err) = serde_json::from_str::<ErrorResponse>(&raw) {
            Error::Integration {
                status: status.as_u16(),
                message: err.message.unwrap_or_else(|| status.to_string()),
                code: err.code,
            }
        } else {
            Error::Integration {
                status: status.as_u16(),
                message: if raw.is_empty() {
                    status.to_string()
                } else {
                    body_preview(raw.as_bytes())
                },
                code: None,
            }
        }
    }

    // ── Pagination helper ────────────────────────────────────────────

    /// Require complete pages before replacing a snapshot or reporting a list.
    pub(crate) async fn paginate_complete<T, F, Fut>(
        &self,
        limit: i32,
        fetch: F,
    ) -> Result<Vec<T>, Error>
    where
        F: Fn(i64, i32) -> Fut,
        Fut: Future<Output = Result<types::Page<T>, Error>>,
    {
        Self::collect_pages(limit, fetch, true).await
    }

    /// Collect all pages into a single `Vec<T>`.
    pub async fn paginate_all<T, F, Fut>(&self, limit: i32, fetch: F) -> Result<Vec<T>, Error>
    where
        F: Fn(i64, i32) -> Fut,
        Fut: Future<Output = Result<types::Page<T>, Error>>,
    {
        Self::collect_pages(limit, fetch, false).await
    }

    async fn collect_pages<T, F, Fut>(limit: i32, fetch: F, strict: bool) -> Result<Vec<T>, Error>
    where
        F: Fn(i64, i32) -> Fut,
        Fut: Future<Output = Result<types::Page<T>, Error>>,
    {
        let mut total = None;
        let mut all = Vec::new();
        let mut offset: i64 = 0;
        let mut fetched: i64 = 0;

        loop {
            let page = fetch(offset, limit).await?;
            if strict
                && (page.offset != offset
                    || usize::try_from(page.count).ok() != Some(page.data.len())
                    || (page.data.is_empty() && offset < page.total_count)
                    || offset.saturating_add(i64::from(page.count)) > page.total_count
                    || *total.get_or_insert(page.total_count) != page.total_count)
            {
                return Err(Error::Deserialization {
                    message: format!(
                        "incomplete page at offset {offset}: decoded {} of {} records, total {}",
                        page.data.len(),
                        page.count,
                        page.total_count
                    ),
                    body: String::new().into(),
                });
            }
            // Pagination must advance by the number of items the server
            // returned on the wire, not by `data.len()`: the lenient page
            // decode drops unparseable items, and a dropped item on a full
            // page would otherwise fake a short page and truncate the scan.
            let wire_received = usize::try_from(page.count)
                .unwrap_or(0)
                .max(page.data.len());
            fetched += i64::try_from(wire_received).unwrap_or(i64::MAX);
            all.extend(page.data);

            // A zero-progress page terminates unconditionally: it covers a
            // non-positive limit and servers that return empty pages with a
            // positive totalCount, either of which would otherwise loop
            // forever refetching offset 0.
            // Controllers can clamp a requested page size. A short page is
            // not completion when totalCount still advertises more rows.
            if wire_received == 0 || fetched >= page.total_count {
                break;
            }

            offset += i64::try_from(wire_received).unwrap_or(i64::MAX);
        }

        Ok(all)
    }
}
