use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Ordinary reads omit portal contact fields and personal WiFi credentials.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HotspotGuest {
    pub id: Uuid,
    pub mac_address: String,
    pub authorization: GuestAuthorization,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestAuthorization {
    pub authorization_method: String,
    pub authorized_at: String,
    pub expires_at: String,
    pub voucher_id: Option<Uuid>,
    #[serde(rename = "dataUsageLimitMBytes")]
    pub data_usage_limit_mbytes: Option<u64>,
    pub rx_rate_limit_kbps: Option<u64>,
    pub tx_rate_limit_kbps: Option<u64>,
    pub usage: Option<GuestUsage>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestUsage {
    pub bytes: u64,
    pub duration_sec: u64,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestEndResult {
    pub unauthorized_guest_device_count: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestPassword {
    pub ssid: String,
    pub chosen_by_guest: bool,
    #[serde(skip_serializing)]
    pub password: Option<SecretString>,
}
