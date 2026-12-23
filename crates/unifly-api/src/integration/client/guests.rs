use super::types::{GuestEndResult, GuestPassword, HotspotGuest, Page};
use super::{Error, IntegrationClient};
use serde::de::DeserializeOwned;
use uuid::Uuid;

fn path(site: &Uuid) -> String {
    format!("v1/sites/{site}/hotspot/guests")
}

impl IntegrationClient {
    // An administrator response may contain a password even for a GET.
    // Never include the response, serde field values or a preview in errors.
    async fn guest_response<T: DeserializeOwned>(
        &self,
        req: reqwest::RequestBuilder,
    ) -> Result<T, Error> {
        let response = self.send(req).await?;
        let status = response.status();
        if !status.is_success() {
            return Err(match self.parse_error(status, response).await {
                Error::Integration { .. } => Error::Integration {
                    status: status.as_u16(),
                    message: "hotspot guest request failed".into(),
                    code: None,
                },
                error => error,
            });
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|e| Error::from_transport(e, self.timeout))?;
        serde_json::from_slice(&bytes).map_err(|_| Error::Deserialization {
            message: "invalid hotspot guest response".into(),
            body: String::new().into(),
        })
    }

    pub async fn list_guests(
        &self,
        site: &Uuid,
        offset: i64,
        limit: i32,
        filter: Option<&str>,
    ) -> Result<Page<HotspotGuest>, Error> {
        let mut req = self
            .http
            .get(self.url(&path(site)))
            .query(&[("offset", offset), ("limit", i64::from(limit))]);
        if let Some(f) = filter {
            req = req.query(&[("filter", f)]);
        }
        self.guest_response(req).await
    }

    pub async fn get_guest(&self, site: &Uuid, id: &Uuid) -> Result<HotspotGuest, Error> {
        self.guest_response(self.http.get(self.url(&format!("{}/{id}", path(site)))))
            .await
    }

    pub async fn end_guest(&self, site: &Uuid, id: &Uuid) -> Result<GuestEndResult, Error> {
        self.guest_response(self.http.delete(self.url(&format!("{}/{id}", path(site)))))
            .await
    }

    pub async fn end_guests(&self, site: &Uuid, filter: &str) -> Result<GuestEndResult, Error> {
        if filter.trim().is_empty() {
            return Err(Error::UnsupportedOperation(
                "ending guest access without a filter",
            ));
        }
        self.guest_response(
            self.http
                .delete(self.url(&path(site)))
                .query(&[("filter", filter)]),
        )
        .await
    }

    pub async fn issue_guest_password(
        &self,
        site: &Uuid,
        id: &Uuid,
    ) -> Result<GuestPassword, Error> {
        self.guest_response(
            self.http
                .post(self.url(&format!("{}/{id}/personal-wifi-password", path(site)))),
        )
        .await.map_err(|err|match err{
            Error::Integration{status:409,..}=>Error::Integration{
                status:409,code:None,message:"Check whether personal WiFi passwords are enabled, the WiFi is available and the site has room for another password.".into()
            },
            other=>other,
        })
    }

    pub async fn revoke_guest_password(&self, site: &Uuid, id: &Uuid) -> Result<(), Error> {
        let url = self.url(&format!("{}/{id}/personal-wifi-password", path(site)));
        let response = self.send(self.http.delete(url)).await?;
        self.handle_empty(response)
            .await
            .map_err(|error| match error {
                Error::Integration { status, .. } => Error::Integration {
                    status,
                    code: None,
                    message: "hotspot password revocation failed".into(),
                },
                e => e,
            })
    }
}
