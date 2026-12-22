use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// Source endpoint of a firewall policy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirewallPolicySource {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traffic_filter: Option<SourceTrafficFilter>,
}

/// Destination endpoint of a firewall policy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirewallPolicyDestination {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traffic_filter: Option<DestTrafficFilter>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SourceTrafficFilter {
    #[serde(rename = "NETWORK")]
    Network {
        #[serde(rename = "networkFilter")]
        network_filter: NetworkFilter,
        #[serde(
            rename = "macAddressFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        mac_address_filter: Option<String>,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(rename = "IP_ADDRESS")]
    IpAddress {
        #[serde(rename = "ipAddressFilter")]
        ip_address_filter: IpAddressFilter,
        #[serde(
            rename = "macAddressFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        mac_address_filter: Option<String>,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(rename = "MAC_ADDRESS")]
    MacAddress {
        #[serde(rename = "macAddressFilter")]
        mac_address_filter: MacAddressFilter,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(rename = "PORT")]
    Port {
        #[serde(rename = "portFilter")]
        port_filter: PortFilter,
    },
    #[serde(rename = "REGION")]
    Region {
        #[serde(rename = "regionFilter")]
        region_filter: RegionFilter,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(rename = "DOMAIN")]
    Domain {
        #[serde(rename = "domainFilter")]
        domain_filter: DomainFilter,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(rename = "VPN_SERVER")]
    VpnServer {
        #[serde(rename = "vpnServerFilter")]
        vpn_server_filter: VpnServerFilter,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(rename = "SITE_TO_SITE_VPN_TUNNEL")]
    SiteToSiteVpnTunnel {
        #[serde(rename = "siteToSiteVpnTunnelFilter")]
        site_to_site_vpn_tunnel_filter: SiteToSiteVpnTunnelFilter,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(rename = "IPV6_IID")]
    Ipv6Iid {
        #[serde(rename = "ipv6IidFilter")]
        ipv6_iid_filter: Ipv6IidFilter,
        #[serde(
            rename = "macAddressFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        mac_address_filter: Option<String>,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum DestTrafficFilter {
    #[serde(rename = "NETWORK")]
    Network {
        #[serde(rename = "networkFilter")]
        network_filter: NetworkFilter,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(rename = "IP_ADDRESS")]
    IpAddress {
        #[serde(rename = "ipAddressFilter")]
        ip_address_filter: IpAddressFilter,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(rename = "PORT")]
    Port {
        #[serde(rename = "portFilter")]
        port_filter: PortFilter,
    },
    #[serde(rename = "REGION")]
    Region {
        #[serde(rename = "regionFilter")]
        region_filter: RegionFilter,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(rename = "APPLICATION")]
    Application {
        #[serde(rename = "applicationFilter")]
        application_filter: ApplicationFilter,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(rename = "APPLICATION_CATEGORY")]
    ApplicationCategory {
        #[serde(rename = "applicationCategoryFilter")]
        application_category_filter: ApplicationCategoryFilter,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(rename = "DOMAIN")]
    Domain {
        #[serde(rename = "domainFilter")]
        domain_filter: DomainFilter,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(rename = "VPN_SERVER")]
    VpnServer {
        #[serde(rename = "vpnServerFilter")]
        vpn_server_filter: VpnServerFilter,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(rename = "SITE_TO_SITE_VPN_TUNNEL")]
    SiteToSiteVpnTunnel {
        #[serde(rename = "siteToSiteVpnTunnelFilter")]
        site_to_site_vpn_tunnel_filter: SiteToSiteVpnTunnelFilter,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(rename = "IPV6_IID")]
    Ipv6Iid {
        #[serde(rename = "ipv6IidFilter")]
        ipv6_iid_filter: Ipv6IidFilter,
        #[serde(
            rename = "portFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        port_filter: Option<PortFilter>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VpnServerFilter {
    pub vpn_server_ids: Vec<Uuid>,
    pub match_opposite: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteToSiteVpnTunnelFilter {
    pub site_to_site_vpn_tunnel_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ipv6IidFilter {
    pub ipv6_iid: String,
    pub match_opposite: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkFilter {
    pub network_ids: Vec<Uuid>,
    #[serde(default)]
    pub match_opposite: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum IpAddressFilter {
    #[serde(rename = "IP_ADDRESSES", alias = "SPECIFIC")]
    Specific {
        #[serde(default)]
        items: Vec<IpAddressItem>,
        #[serde(default, rename = "matchOpposite")]
        match_opposite: bool,
    },
    #[serde(rename = "TRAFFIC_MATCHING_LIST")]
    TrafficMatchingList {
        #[serde(rename = "trafficMatchingListId")]
        traffic_matching_list_id: Uuid,
        #[serde(default, rename = "matchOpposite")]
        match_opposite: bool,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum IpAddressItem {
    #[serde(rename = "IP_ADDRESS")]
    Address { value: String },
    #[serde(rename = "IP_ADDRESS_RANGE", alias = "RANGE")]
    Range { start: String, stop: String },
    #[serde(rename = "SUBNET")]
    Subnet { value: String },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum PortFilter {
    #[serde(rename = "PORTS", alias = "VALUE")]
    Ports {
        #[serde(default)]
        items: Vec<PortItem>,
        #[serde(default, rename = "matchOpposite")]
        match_opposite: bool,
    },
    #[serde(rename = "TRAFFIC_MATCHING_LIST")]
    TrafficMatchingList {
        #[serde(rename = "trafficMatchingListId")]
        traffic_matching_list_id: Uuid,
        #[serde(default, rename = "matchOpposite")]
        match_opposite: bool,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum PortItem {
    #[serde(rename = "PORT_NUMBER")]
    Number {
        #[serde(
            deserialize_with = "deserialize_port_value",
            serialize_with = "serialize_port_value"
        )]
        value: String,
    },
    #[serde(rename = "PORT_NUMBER_RANGE", alias = "PORT_RANGE")]
    Range {
        // Writes follow the OpenAPI shape; reads also accept older field spellings.
        #[serde(
            rename = "start",
            alias = "startPort",
            deserialize_with = "deserialize_port_value",
            serialize_with = "serialize_port_value"
        )]
        start_port: String,
        #[serde(
            rename = "stop",
            alias = "endPort",
            deserialize_with = "deserialize_port_value",
            serialize_with = "serialize_port_value"
        )]
        end_port: String,
    },
    #[serde(other)]
    Unknown,
}

fn serialize_port_value<S>(value: &str, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    let port = value
        .parse::<std::num::NonZeroU16>()
        .map_err(serde::ser::Error::custom)?;
    serializer.serialize_u16(port.get())
}

fn deserialize_port_value<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct PortValueVisitor;

    impl serde::de::Visitor<'_> for PortValueVisitor {
        type Value = String;

        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("a port number as string or integer")
        }

        fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<String, E> {
            Ok(value.to_string())
        }

        fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<String, E> {
            Ok(value.to_string())
        }

        fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<String, E> {
            Ok(value.to_string())
        }
    }

    deserializer.deserialize_any(PortValueVisitor)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacAddressFilter {
    pub mac_addresses: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationFilter {
    pub application_ids: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationCategoryFilter {
    pub application_category_ids: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegionFilter {
    pub regions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum DomainFilter {
    #[serde(rename = "DOMAINS", alias = "SPECIFIC")]
    Specific { domains: Vec<String> },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirewallPolicyResponse {
    /// Integration UUID. Legacy user policies migrated from pre-zone firewall
    /// config can arrive without one.
    #[serde(default)]
    pub id: Option<Uuid>,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub enabled: bool,
    pub action: Value,
    pub ip_protocol_scope: Option<Value>,
    #[serde(default)]
    pub logging_enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_flow_enabled: Option<bool>,
    pub metadata: Option<Value>,
    #[serde(default)]
    pub source: Option<FirewallPolicySource>,
    #[serde(default)]
    pub destination: Option<FirewallPolicyDestination>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirewallPolicyCreateUpdate {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub enabled: bool,
    pub action: Value,
    pub source: Value,
    pub destination: Value,
    pub ip_protocol_scope: Value,
    pub logging_enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_flow_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ipsec_filter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schedule: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection_state_filter: Option<Vec<String>>,
}

/// The fields the controller's PATCH takes. Whether a policy is enabled is
/// not one of them: that goes through a full update.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirewallPolicyPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logging_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_flow_enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirewallPolicyOrderingEnvelope {
    pub ordered_firewall_policy_ids: FirewallPolicyOrdering,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirewallPolicyOrdering {
    pub before_system_defined: Vec<Uuid>,
    pub after_system_defined: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirewallZoneResponse {
    pub id: Uuid,
    pub name: String,
    pub network_ids: Vec<Uuid>,
    pub metadata: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirewallZoneCreateUpdate {
    pub name: String,
    pub network_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AclRuleResponse {
    pub id: Uuid,
    pub name: String,
    #[serde(rename = "type")]
    pub rule_type: String,
    pub action: String,
    pub enabled: bool,
    pub index: i32,
    pub description: Option<String>,
    pub source_filter: Option<Value>,
    pub destination_filter: Option<Value>,
    pub enforcing_device_filter: Option<Value>,
    pub metadata: Value,
    /// Everything else the controller returned, such as an IPv4 rule's
    /// `protocolFilter` and a MAC rule's `networkIdFilter`. An update
    /// replaces the whole rule, so these go back with it.
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AclRuleCreateUpdate {
    pub name: String,
    #[serde(rename = "type")]
    pub rule_type: String,
    pub action: String,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_filter: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination_filter: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enforcing_device_filter: Option<Value>,
    /// Fields this type does not name. An update carries the fetched
    /// rule's here, so the replacement keeps them.
    #[serde(flatten, default)]
    pub extra: HashMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AclRuleOrdering {
    pub ordered_acl_rule_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DnsPolicyResponse {
    pub id: Uuid,
    #[serde(rename = "type")]
    pub policy_type: String,
    pub enabled: bool,
    pub domain: Option<String>,
    pub metadata: Value,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DnsPolicyCreateUpdate {
    #[serde(rename = "type")]
    pub policy_type: String,
    pub enabled: bool,
    #[serde(flatten)]
    pub fields: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrafficMatchingListResponse {
    pub id: Uuid,
    pub name: String,
    #[serde(rename = "type")]
    pub list_type: String,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrafficMatchingListCreateUpdate {
    pub name: String,
    #[serde(rename = "type")]
    pub list_type: String,
    #[serde(flatten)]
    pub fields: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoucherResponse {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub created_at: String,
    pub activated_at: Option<String>,
    pub expires_at: Option<String>,
    pub expired: bool,
    pub time_limit_minutes: i64,
    pub authorized_guest_count: i64,
    pub authorized_guest_limit: Option<i64>,
    pub data_usage_limit_m_bytes: Option<i64>,
    pub rx_rate_limit_kbps: Option<i64>,
    pub tx_rate_limit_kbps: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoucherCreateRequest {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i32>,
    pub time_limit_minutes: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authorized_guest_limit: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_usage_limit_m_bytes: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rx_rate_limit_kbps: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tx_rate_limit_kbps: Option<i64>,
}

/// What creating vouchers returns: the new ones, under one key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoucherCreationResult {
    pub vouchers: Vec<VoucherResponse>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoucherDeletionResults {
    #[serde(flatten)]
    pub fields: HashMap<String, Value>,
}

// ── NAT Policies ────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NatPolicyResponse {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub enabled: bool,
    #[serde(rename = "type")]
    pub nat_type: String,
    #[serde(default)]
    pub interface_id: Option<Uuid>,
    #[serde(default)]
    pub protocol: Option<String>,
    #[serde(default)]
    pub source: Option<Value>,
    #[serde(default)]
    pub destination: Option<Value>,
    #[serde(default)]
    pub translated_address: Option<String>,
    #[serde(default)]
    pub translated_port: Option<String>,
    pub metadata: Option<Value>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NatPolicyCreateUpdate {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub enabled: bool,
    #[serde(rename = "type")]
    pub nat_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interface_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translated_address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translated_port: Option<String>,
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{IpAddressFilter, PortFilter, PortItem};

    #[test]
    fn port_filter_accepts_value_alias_and_numeric_ports() {
        let filter: PortFilter = serde_json::from_value(serde_json::json!({
            "type": "VALUE",
            "items": [
                { "type": "PORT_NUMBER", "value": 443 },
                { "type": "PORT_RANGE", "startPort": 8000, "endPort": "9000" }
            ],
            "matchOpposite": true
        }))
        .unwrap();

        match filter {
            PortFilter::Ports {
                items,
                match_opposite,
            } => {
                assert!(match_opposite);
                assert_eq!(
                    items,
                    vec![
                        PortItem::Number {
                            value: "443".into()
                        },
                        PortItem::Range {
                            start_port: "8000".into(),
                            end_port: "9000".into()
                        },
                    ]
                );
            }
            other => panic!("unexpected filter: {other:?}"),
        }
    }

    #[test]
    fn ip_address_filter_accepts_specific_alias() {
        let filter: IpAddressFilter = serde_json::from_value(serde_json::json!({
            "type": "SPECIFIC",
            "items": [{ "type": "IP_ADDRESS", "value": "192.168.1.10" }],
            "matchOpposite": false
        }))
        .unwrap();

        assert!(matches!(filter, IpAddressFilter::Specific { .. }));
    }

    #[test]
    fn port_item_range_serializes_as_port_number_range() {
        let item = PortItem::Range {
            start_port: "49152".into(),
            end_port: "65535".into(),
        };
        let json = serde_json::to_value(&item).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "type": "PORT_NUMBER_RANGE", "start": 49152, "stop": 65535
            })
        );
    }

    #[test]
    fn port_numbers_serialize_as_integers() {
        let item = PortItem::Number {
            value: "443".into(),
        };
        assert_eq!(
            serde_json::to_value(item).unwrap(),
            serde_json::json!({
                "type": "PORT_NUMBER", "value": 443
            })
        );
    }

    #[test]
    fn port_item_range_deserializes_from_port_range_alias() {
        let item: PortItem = serde_json::from_value(serde_json::json!({
            "type": "PORT_RANGE",
            "startPort": "8000",
            "endPort": "9000"
        }))
        .unwrap();
        assert!(
            matches!(item, PortItem::Range { .. }),
            "PORT_RANGE alias must still deserialize"
        );
    }

    #[test]
    fn port_item_range_deserializes_from_spec_start_stop_fields() {
        // The wire shape per the OpenAPI `Number range port matching` schema
        // and the controller behavior reported in issue #26.
        let item: PortItem = serde_json::from_value(serde_json::json!({
            "type": "PORT_NUMBER_RANGE",
            "start": 8000,
            "stop": 9000
        }))
        .unwrap();
        assert_eq!(
            item,
            PortItem::Range {
                start_port: "8000".into(),
                end_port: "9000".into()
            }
        );
    }

    #[test]
    fn ip_address_item_tolerates_unknown_type() {
        let filter: IpAddressFilter = serde_json::from_value(serde_json::json!({
            "type": "SPECIFIC",
            "items": [{ "type": "GEOIP_FANCY_FUTURE", "value": "whatever" }],
            "matchOpposite": false
        }))
        .unwrap();

        match filter {
            IpAddressFilter::Specific { items, .. } => {
                assert_eq!(items, vec![super::IpAddressItem::Unknown]);
            }
            other => panic!("unexpected filter: {other:?}"),
        }
    }

    #[test]
    fn port_item_writes_refuse_port_zero_and_out_of_range() {
        for bad in ["0", "65536", "-1"] {
            let item = PortItem::Number { value: bad.into() };
            assert!(
                serde_json::to_value(&item).is_err(),
                "{bad:?} must not serialize"
            );
        }
        let item = PortItem::Range {
            start_port: "1".into(),
            end_port: "65535".into(),
        };
        assert_eq!(
            serde_json::to_value(&item).unwrap(),
            serde_json::json!({"type": "PORT_NUMBER_RANGE", "start": 1, "stop": 65535})
        );
    }
}
