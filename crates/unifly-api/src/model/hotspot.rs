// ── Hotspot / voucher domain types ──

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::common::DataSource;
use super::entity_id::EntityId;

/// Voucher for guest hotspot access.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Voucher {
    pub id: EntityId,
    pub code: String,
    pub name: Option<String>,
    #[serde(serialize_with = "super::timestamp::optional")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "super::timestamp::optional")]
    pub activated_at: Option<Timestamp>,
    #[serde(serialize_with = "super::timestamp::optional")]
    pub expires_at: Option<Timestamp>,
    pub expired: bool,
    pub time_limit_minutes: Option<u32>,
    pub data_usage_limit_mb: Option<u64>,
    pub authorized_guest_limit: Option<u32>,
    pub authorized_guest_count: Option<u32>,
    pub rx_rate_limit_kbps: Option<u64>,
    pub tx_rate_limit_kbps: Option<u64>,

    #[serde(skip)]
    #[allow(dead_code)]
    pub(crate) source: DataSource,
}
