//! Network ACL writes. An endpoint is a selector, optionally constrained by ports.

use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use crate::model::{AclAction, AclRuleType};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum AclProtocol {
    Tcp,
    Udp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "SCREAMING_SNAKE_CASE",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum AclEndpoint {
    Networks {
        network_ids: Vec<Uuid>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "present"
        )]
        port_filter: Option<Vec<u16>>,
    },
    IpAddressesOrSubnets {
        ip_addresses_or_subnets: Vec<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "present"
        )]
        port_filter: Option<Vec<u16>>,
    },
    Ports {
        port_filter: Vec<u16>,
    },
    MacAddresses {
        mac_addresses: Vec<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "present"
        )]
        prefix_length: Option<u8>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "UPPERCASE",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum AclDeviceFilter {
    Devices { device_ids: Vec<Uuid> },
}

// An omitted filter means "keep the existing value" on PUT. An explicit
// null must not silently become an omitted filter or an unrestricted create.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

fn enabled() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateAclRuleRequest {
    pub name: String,
    #[serde(rename = "type", alias = "rule_type")]
    pub rule_type: AclRuleType,
    pub action: AclAction,
    #[serde(default = "enabled")]
    pub enabled: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub description: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present",
        alias = "source_filter"
    )]
    pub source_filter: Option<AclEndpoint>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present",
        alias = "destination_filter"
    )]
    pub destination_filter: Option<AclEndpoint>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present",
        alias = "protocol_filter"
    )]
    pub protocol_filter: Option<Vec<AclProtocol>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present",
        alias = "network_id_filter"
    )]
    pub network_id_filter: Option<Uuid>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present",
        alias = "enforcing_device_filter"
    )]
    pub enforcing_device_filter: Option<AclDeviceFilter>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateAclRuleRequest {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub name: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present",
        rename = "type",
        alias = "rule_type"
    )]
    pub rule_type: Option<AclRuleType>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub action: Option<AclAction>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub enabled: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub description: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present",
        alias = "source_filter"
    )]
    pub source_filter: Option<AclEndpoint>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present",
        alias = "destination_filter"
    )]
    pub destination_filter: Option<AclEndpoint>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present",
        alias = "protocol_filter"
    )]
    pub protocol_filter: Option<Vec<AclProtocol>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present",
        alias = "network_id_filter"
    )]
    pub network_id_filter: Option<Uuid>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present",
        alias = "enforcing_device_filter"
    )]
    pub enforcing_device_filter: Option<AclDeviceFilter>,
    /// Edit only the port constraint on the existing source selector.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub source_ports: Option<Vec<u16>>,
    /// Edit only the port constraint on the existing destination selector.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub destination_ports: Option<Vec<u16>>,
}
