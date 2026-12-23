use crate::integration_types;
use crate::model::common::DataSource;
use crate::model::entity_id::EntityId;
use crate::model::firewall::{
    AclAction, AclRule, AclRuleType, FirewallAction, FirewallGroup, FirewallGroupType,
    FirewallPolicy, FirewallZone, IpSpec, PolicyEndpoint, PortSpec, TrafficFilter,
};

use super::helpers::origin_from_metadata;

mod scope;

// ── Firewall Policy ──────────────────────────────────────────────

impl From<integration_types::FirewallPolicyResponse> for FirewallPolicy {
    fn from(p: integration_types::FirewallPolicyResponse) -> Self {
        let action = p.action.get("type").and_then(|v| v.as_str()).map_or(
            FirewallAction::Block,
            |a| match a {
                "ALLOW" => FirewallAction::Allow,
                "REJECT" => FirewallAction::Reject,
                _ => FirewallAction::Block,
            },
        );

        #[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
        let index = p
            .extra
            .get("index")
            .and_then(serde_json::Value::as_i64)
            .map(|i| i as i32);

        let source_endpoint =
            convert_policy_endpoint(p.source.as_ref(), p.extra.get("sourceFirewallZoneId"));
        let destination_endpoint = convert_dest_policy_endpoint(
            p.destination.as_ref(),
            p.extra.get("destinationFirewallZoneId"),
        );

        let source_summary = source_endpoint.filter.as_ref().map(TrafficFilter::summary);
        let destination_summary = destination_endpoint
            .filter
            .as_ref()
            .map(TrafficFilter::summary);

        let ip_version = p
            .ip_protocol_scope
            .as_ref()
            .and_then(|v| v.get("ipVersion"))
            .and_then(|v| v.as_str())
            .map_or(crate::model::firewall::IpVersion::Both, |s| match s {
                "IPV4_ONLY" | "IPV4" => crate::model::firewall::IpVersion::Ipv4,
                "IPV6_ONLY" | "IPV6" => crate::model::firewall::IpVersion::Ipv6,
                _ => crate::model::firewall::IpVersion::Both,
            });

        let ipsec_mode = p
            .extra
            .get("ipsecFilter")
            .and_then(|v| v.as_str())
            .map(String::from);

        let connection_states = p
            .extra
            .get("connectionStateFilter")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();

        let id = p.id.map_or_else(
            || synthesize_legacy_policy_id(&source_endpoint, &destination_endpoint, index, &p.name),
            EntityId::Uuid,
        );

        FirewallPolicy {
            id,
            name: p.name,
            description: p.description,
            enabled: p.enabled,
            index,
            action,
            ip_version,
            source: source_endpoint,
            destination: destination_endpoint,
            source_summary,
            destination_summary,
            protocol_summary: scope::protocol_summary(p.ip_protocol_scope.as_ref()),
            schedule: scope::schedule_summary(p.extra.get("schedule")),
            ipsec_mode,
            connection_states,
            logging_enabled: p.logging_enabled,
            report_flow_enabled: p.report_flow_enabled,
            origin: p.metadata.as_ref().and_then(origin_from_metadata),
            data_source: DataSource::IntegrationApi,
        }
    }
}

fn synthesize_legacy_policy_id(
    source: &PolicyEndpoint,
    destination: &PolicyEndpoint,
    index: Option<i32>,
    name: &str,
) -> EntityId {
    let src = source
        .zone_id
        .as_ref()
        .map_or_else(|| "none".to_owned(), ToString::to_string);
    let dst = destination
        .zone_id
        .as_ref()
        .map_or_else(|| "none".to_owned(), ToString::to_string);
    let idx = index.map_or_else(|| "noindex".to_owned(), |i| i.to_string());
    EntityId::Legacy(format!("fwp:legacy:{src}:{dst}:{idx}:{name}"))
}

fn convert_policy_endpoint(
    endpoint: Option<&integration_types::FirewallPolicySource>,
    flat_zone_id: Option<&serde_json::Value>,
) -> PolicyEndpoint {
    if let Some(ep) = endpoint {
        PolicyEndpoint {
            zone_id: ep.zone_id.map(EntityId::Uuid),
            filter: ep
                .traffic_filter
                .as_ref()
                .map(convert_source_traffic_filter),
        }
    } else {
        let zone_id = flat_zone_id
            .and_then(|v| v.as_str())
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
            .map(EntityId::Uuid);
        PolicyEndpoint {
            zone_id,
            filter: None,
        }
    }
}

fn convert_dest_policy_endpoint(
    endpoint: Option<&integration_types::FirewallPolicyDestination>,
    flat_zone_id: Option<&serde_json::Value>,
) -> PolicyEndpoint {
    if let Some(ep) = endpoint {
        PolicyEndpoint {
            zone_id: ep.zone_id.map(EntityId::Uuid),
            filter: ep.traffic_filter.as_ref().map(convert_dest_traffic_filter),
        }
    } else {
        let zone_id = flat_zone_id
            .and_then(|v| v.as_str())
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
            .map(EntityId::Uuid);
        PolicyEndpoint {
            zone_id,
            filter: None,
        }
    }
}

fn convert_source_traffic_filter(f: &integration_types::SourceTrafficFilter) -> TrafficFilter {
    use integration_types::SourceTrafficFilter as S;
    match f {
        S::Network {
            network_filter,
            mac_address_filter,
            port_filter,
        } => TrafficFilter::Network {
            network_ids: network_filter
                .network_ids
                .iter()
                .copied()
                .map(EntityId::Uuid)
                .collect(),
            match_opposite: network_filter.match_opposite,
            mac_addresses: mac_address_filter
                .as_ref()
                .map(|mac| vec![mac.clone()])
                .unwrap_or_default(),
            ports: port_filter.as_ref().map(convert_port_filter),
        },
        S::IpAddress {
            ip_address_filter,
            mac_address_filter,
            port_filter,
        } => TrafficFilter::IpAddress {
            addresses: convert_ip_address_filter(ip_address_filter),
            match_opposite: ip_filter_match_opposite(ip_address_filter),
            mac_addresses: mac_address_filter
                .as_ref()
                .map(|mac| vec![mac.clone()])
                .unwrap_or_default(),
            ports: port_filter.as_ref().map(convert_port_filter),
        },
        S::MacAddress {
            mac_address_filter,
            port_filter,
        } => TrafficFilter::MacAddress {
            mac_addresses: mac_address_filter.mac_addresses.clone(),
            ports: port_filter.as_ref().map(convert_port_filter),
        },
        S::Port { port_filter } => TrafficFilter::Port {
            ports: convert_port_filter(port_filter),
        },
        S::Region {
            region_filter,
            port_filter,
        } => TrafficFilter::Region {
            regions: region_filter.regions.clone(),
            ports: port_filter.as_ref().map(convert_port_filter),
        },
        S::Domain {
            domain_filter,
            port_filter,
        } => {
            let domains = match domain_filter {
                integration_types::DomainFilter::Specific { domains } => domains.clone(),
                integration_types::DomainFilter::Unknown => Vec::new(),
            };
            TrafficFilter::Domain {
                domains,
                ports: port_filter.as_ref().map(convert_port_filter),
            }
        }
        S::VpnServer { port_filter, .. } => TrafficFilter::Other {
            raw_type: "VPN_SERVER".into(),
            ports: port_filter.as_ref().map(convert_port_filter),
        },
        S::SiteToSiteVpnTunnel { port_filter, .. } => TrafficFilter::Other {
            raw_type: "SITE_TO_SITE_VPN_TUNNEL".into(),
            ports: port_filter.as_ref().map(convert_port_filter),
        },
        S::Ipv6Iid { port_filter, .. } => TrafficFilter::Other {
            raw_type: "IPV6_IID".into(),
            ports: port_filter.as_ref().map(convert_port_filter),
        },
        S::Unknown => TrafficFilter::Other {
            raw_type: "UNKNOWN".into(),
            ports: None,
        },
    }
}

fn convert_dest_traffic_filter(f: &integration_types::DestTrafficFilter) -> TrafficFilter {
    use integration_types::DestTrafficFilter as D;
    match f {
        D::Network {
            network_filter,
            port_filter,
        } => TrafficFilter::Network {
            network_ids: network_filter
                .network_ids
                .iter()
                .copied()
                .map(EntityId::Uuid)
                .collect(),
            match_opposite: network_filter.match_opposite,
            mac_addresses: Vec::new(),
            ports: port_filter.as_ref().map(convert_port_filter),
        },
        D::IpAddress {
            ip_address_filter,
            port_filter,
        } => TrafficFilter::IpAddress {
            addresses: convert_ip_address_filter(ip_address_filter),
            match_opposite: ip_filter_match_opposite(ip_address_filter),
            mac_addresses: Vec::new(),
            ports: port_filter.as_ref().map(convert_port_filter),
        },
        D::Port { port_filter } => TrafficFilter::Port {
            ports: convert_port_filter(port_filter),
        },
        D::Region {
            region_filter,
            port_filter,
        } => TrafficFilter::Region {
            regions: region_filter.regions.clone(),
            ports: port_filter.as_ref().map(convert_port_filter),
        },
        D::Application {
            application_filter,
            port_filter,
        } => TrafficFilter::Application {
            application_ids: application_filter.application_ids.clone(),
            ports: port_filter.as_ref().map(convert_port_filter),
        },
        D::ApplicationCategory {
            application_category_filter,
            port_filter,
        } => TrafficFilter::ApplicationCategory {
            category_ids: application_category_filter.application_category_ids.clone(),
            ports: port_filter.as_ref().map(convert_port_filter),
        },
        D::Domain {
            domain_filter,
            port_filter,
        } => {
            let domains = match domain_filter {
                integration_types::DomainFilter::Specific { domains } => domains.clone(),
                integration_types::DomainFilter::Unknown => Vec::new(),
            };
            TrafficFilter::Domain {
                domains,
                ports: port_filter.as_ref().map(convert_port_filter),
            }
        }
        D::VpnServer { port_filter, .. } => TrafficFilter::Other {
            raw_type: "VPN_SERVER".into(),
            ports: port_filter.as_ref().map(convert_port_filter),
        },
        D::SiteToSiteVpnTunnel { port_filter, .. } => TrafficFilter::Other {
            raw_type: "SITE_TO_SITE_VPN_TUNNEL".into(),
            ports: port_filter.as_ref().map(convert_port_filter),
        },
        D::Ipv6Iid { port_filter, .. } => TrafficFilter::Other {
            raw_type: "IPV6_IID".into(),
            ports: port_filter.as_ref().map(convert_port_filter),
        },
        D::Unknown => TrafficFilter::Other {
            raw_type: "UNKNOWN".into(),
            ports: None,
        },
    }
}

fn convert_port_filter(pf: &integration_types::PortFilter) -> PortSpec {
    match pf {
        integration_types::PortFilter::Ports {
            items,
            match_opposite,
        } => PortSpec::Values {
            items: items
                .iter()
                .map(|item| match item {
                    integration_types::PortItem::Number { value } => value.clone(),
                    integration_types::PortItem::Range {
                        start_port,
                        end_port,
                    } => format!("{start_port}-{end_port}"),
                    integration_types::PortItem::Unknown => "?".into(),
                })
                .collect(),
            match_opposite: *match_opposite,
        },
        integration_types::PortFilter::TrafficMatchingList {
            traffic_matching_list_id,
            match_opposite,
        } => PortSpec::MatchingList {
            list_id: EntityId::Uuid(*traffic_matching_list_id),
            match_opposite: *match_opposite,
        },
        integration_types::PortFilter::Unknown => PortSpec::Values {
            items: Vec::new(),
            match_opposite: false,
        },
    }
}

fn convert_ip_address_filter(f: &integration_types::IpAddressFilter) -> Vec<IpSpec> {
    match f {
        integration_types::IpAddressFilter::Specific { items, .. } => items
            .iter()
            .map(|item| match item {
                integration_types::IpAddressItem::Address { value } => IpSpec::Address {
                    value: value.clone(),
                },
                integration_types::IpAddressItem::Range { start, stop } => IpSpec::Range {
                    start: start.clone(),
                    stop: stop.clone(),
                },
                integration_types::IpAddressItem::Subnet { value } => IpSpec::Subnet {
                    value: value.clone(),
                },
                integration_types::IpAddressItem::Unknown => IpSpec::Address { value: "?".into() },
            })
            .collect(),
        integration_types::IpAddressFilter::TrafficMatchingList {
            traffic_matching_list_id,
            ..
        } => vec![IpSpec::MatchingList {
            list_id: EntityId::Uuid(*traffic_matching_list_id),
        }],
        integration_types::IpAddressFilter::Unknown => Vec::new(),
    }
}

fn ip_filter_match_opposite(f: &integration_types::IpAddressFilter) -> bool {
    match f {
        integration_types::IpAddressFilter::Specific { match_opposite, .. }
        | integration_types::IpAddressFilter::TrafficMatchingList { match_opposite, .. } => {
            *match_opposite
        }
        integration_types::IpAddressFilter::Unknown => false,
    }
}

// ── Firewall Zone ────────────────────────────────────────────────

impl From<integration_types::FirewallZoneResponse> for FirewallZone {
    fn from(z: integration_types::FirewallZoneResponse) -> Self {
        FirewallZone {
            id: EntityId::Uuid(z.id),
            name: z.name,
            network_ids: z.network_ids.into_iter().map(EntityId::Uuid).collect(),
            origin: origin_from_metadata(&z.metadata),
            source: DataSource::IntegrationApi,
        }
    }
}

// ── ACL Rule ─────────────────────────────────────────────────────

fn acl_endpoint_summary(endpoint: &serde_json::Value) -> String {
    fn values(items: &serde_json::Value) -> String {
        let Some(items) = items.as_array() else {
            return "unknown".into();
        };
        items
            .iter()
            .map(|item| {
                item.as_str()
                    .map_or_else(|| item.to_string(), str::to_owned)
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
    let selector = match endpoint["type"].as_str() {
        Some("NETWORKS") => format!("Networks {}", values(&endpoint["networkIds"])),
        Some("IP_ADDRESSES_OR_SUBNETS") => values(&endpoint["ipAddressesOrSubnets"]),
        Some("MAC_ADDRESSES") => {
            let addresses = values(&endpoint["macAddresses"]);
            return endpoint["prefixLength"].as_u64().map_or_else(
                || addresses.clone(),
                |prefix| format!("{addresses} (prefix {prefix})"),
            );
        }
        Some("PORTS") => return format!("Ports {}", values(&endpoint["portFilter"])),
        _ => return "Unknown filter".into(),
    };
    if endpoint["portFilter"].is_array() {
        format!("{selector} ports {}", values(&endpoint["portFilter"]))
    } else {
        selector
    }
}

impl From<integration_types::AclRuleResponse> for AclRule {
    fn from(r: integration_types::AclRuleResponse) -> Self {
        let rule_type = match r.rule_type.as_str() {
            "MAC" => AclRuleType::Mac,
            _ => AclRuleType::Ipv4,
        };

        let action = match r.action.as_str() {
            "ALLOW" => AclAction::Allow,
            _ => AclAction::Block,
        };

        AclRule {
            id: EntityId::Uuid(r.id),
            name: r.name,
            enabled: r.enabled,
            index: Some(r.index),
            rule_type,
            action,
            source_summary: r.source_filter.as_ref().map(acl_endpoint_summary),
            destination_summary: r.destination_filter.as_ref().map(acl_endpoint_summary),
            source_filter: r.source_filter,
            destination_filter: r.destination_filter,
            enforcing_device_filter: r.enforcing_device_filter,
            protocol_filter: r.extra.get("protocolFilter").cloned(),
            network_id_filter: r.extra.get("networkIdFilter").cloned(),
            origin: origin_from_metadata(&r.metadata),
            source: DataSource::IntegrationApi,
        }
    }
}

// ── Firewall Group ──────────────────────────────────────────────

/// Parse a firewall group from a `rest/firewallgroup` Session API response.
pub fn firewall_group_from_session(v: &serde_json::Value) -> Option<FirewallGroup> {
    let id_str = v.get("_id").and_then(|v| v.as_str())?;
    let name = v.get("name").and_then(|v| v.as_str())?.to_owned();
    let group_type_str = v
        .get("group_type")
        .and_then(|v| v.as_str())
        .unwrap_or("port-group");
    let group_type = match group_type_str {
        "address-group" => FirewallGroupType::AddressGroup,
        "ipv6-address-group" => FirewallGroupType::Ipv6AddressGroup,
        _ => FirewallGroupType::PortGroup,
    };
    let group_members = v
        .get("group_members")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let external_id = v
        .get("external_id")
        .and_then(|v| v.as_str())
        .map(ToOwned::to_owned);

    Some(FirewallGroup {
        id: EntityId::from(id_str.to_owned()),
        external_id,
        name,
        group_type,
        group_members,
        source: DataSource::SessionApi,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::common::EntityOrigin;
    use serde_json::json;

    #[test]
    fn firewall_policy_without_id_synthesizes_legacy_id() {
        let raw = json!({
            "name": "DropInvalid",
            "enabled": true,
            "action": {"type": "DROP"},
            "ipProtocolScope": {"ipVersion": "IPV4_AND_IPV6"},
            "loggingEnabled": true,
            "source": {"zoneId": "fedb7e64-ff34-4dcb-ae6d-9645807b3329"},
            "destination": {"zoneId": "6cfd721d-0c5d-4dde-a2ee-cfdc386ebd9c"},
            "index": 10001
        });

        let response: integration_types::FirewallPolicyResponse =
            serde_json::from_value(raw).expect("legacy policy without id should parse");
        assert!(response.id.is_none());

        let policy = FirewallPolicy::from(response);
        assert_eq!(
            policy.id.to_string(),
            "fwp:legacy:fedb7e64-ff34-4dcb-ae6d-9645807b3329:6cfd721d-0c5d-4dde-a2ee-cfdc386ebd9c:10001:DropInvalid"
        );
        assert_eq!(policy.name, "DropInvalid");
        assert!(policy.logging_enabled);
    }

    #[test]
    fn firewall_group_from_session_parses_port_group() {
        let raw = json!({
            "_id": "69de8b58259db29f6591fb11",
            "external_id": "24740a56-9cb9-4890-a5ac-589d30914a55",
            "name": "HA",
            "group_type": "port-group",
            "group_members": ["80", "8000-8002", "49152-65535"],
            "site_id": "69c9360d0b7006701f3fa23f"
        });
        let group = firewall_group_from_session(&raw).expect("should parse");
        assert_eq!(group.name, "HA");
        assert_eq!(group.group_type, FirewallGroupType::PortGroup);
        assert_eq!(
            group.external_id.as_deref(),
            Some("24740a56-9cb9-4890-a5ac-589d30914a55")
        );
        assert_eq!(group.group_members, vec!["80", "8000-8002", "49152-65535"]);
    }

    #[test]
    fn firewall_group_from_session_parses_address_group() {
        let raw = json!({
            "_id": "69de9bea259db29f65921b92",
            "external_id": "b777b27c-410c-4b40-8489-a61bf1a536d4",
            "name": "Cloud IOT",
            "group_type": "address-group",
            "group_members": ["10.0.30.0/24"],
            "site_id": "69c9360d0b7006701f3fa23f"
        });
        let group = firewall_group_from_session(&raw).expect("should parse");
        assert_eq!(group.name, "Cloud IOT");
        assert_eq!(group.group_type, FirewallGroupType::AddressGroup);
        assert_eq!(group.group_members, vec!["10.0.30.0/24"]);
    }

    #[test]
    fn firewall_group_from_session_returns_none_without_id() {
        let raw = json!({
            "name": "No ID",
            "group_type": "port-group",
            "group_members": ["80"]
        });
        assert!(firewall_group_from_session(&raw).is_none());
    }

    #[test]
    fn firewall_group_from_session_returns_none_without_name() {
        let raw = json!({
            "_id": "abc123",
            "group_type": "port-group",
            "group_members": ["80"]
        });
        assert!(firewall_group_from_session(&raw).is_none());
    }

    #[test]
    fn firewall_group_from_session_defaults_to_port_group() {
        let raw = json!({
            "_id": "abc123",
            "name": "Unknown Type",
            "group_members": ["80"]
        });
        let group = firewall_group_from_session(&raw).expect("should parse");
        assert_eq!(group.group_type, FirewallGroupType::PortGroup);
    }

    #[test]
    fn firewall_group_from_session_handles_empty_members() {
        let raw = json!({
            "_id": "abc123",
            "name": "Empty",
            "group_type": "port-group",
            "group_members": []
        });
        let group = firewall_group_from_session(&raw).expect("should parse");
        assert_eq!(group.group_members, Vec::<String>::new());
    }

    #[test]
    fn acl_rule_keeps_its_evaluation_index() {
        let raw = json!({
            "id": "6f1c1f4e-9a1c-4c55-9f0e-2b8f6f9c0a03",
            "name": "Block cameras",
            "type": "IPV4",
            "action": "BLOCK",
            "enabled": true,
            "index": 3,
            "metadata": {"origin": "USER_DEFINED"}
        });
        let response: integration_types::AclRuleResponse =
            serde_json::from_value(raw).expect("ACL rule should parse");
        assert_eq!(AclRule::from(response).index, Some(3));
    }

    /// The policies a controller derives, such as the return-traffic
    /// policy of an allow rule, are not an admin's to move or delete.
    #[test]
    fn a_derived_policy_and_acl_rule_keep_their_origin() {
        let policy: integration_types::FirewallPolicyResponse = serde_json::from_value(json!({
            "id": "6f1c1f4e-9a1c-4c55-9f0e-2b8f6f9c0a04",
            "name": "Allow Return Traffic", "enabled": true, "index": 30000,
            "action": {"type": "ALLOW", "allowReturnTraffic": false},
            "ipProtocolScope": {"ipVersion": "IPV4_AND_IPV6"},
            "loggingEnabled": false,
            "source": {"zoneId": "fedb7e64-ff34-4dcb-ae6d-9645807b3329"},
            "destination": {"zoneId": "6cfd721d-0c5d-4dde-a2ee-cfdc386ebd9c"},
            "metadata": {"origin": "DERIVED"}
        }))
        .expect("derived policy should parse");
        assert_eq!(
            FirewallPolicy::from(policy).origin,
            Some(EntityOrigin::Derived)
        );

        let rule: integration_types::AclRuleResponse = serde_json::from_value(json!({
            "id": "6f1c1f4e-9a1c-4c55-9f0e-2b8f6f9c0a05",
            "name": "Derived", "type": "IPV4", "action": "ALLOW", "enabled": true,
            "index": 0, "metadata": {"origin": "DERIVED"}
        }))
        .expect("derived ACL rule should parse");
        assert_eq!(AclRule::from(rule).origin, Some(EntityOrigin::Derived));
    }
}
