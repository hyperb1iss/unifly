use std::collections::HashSet;
use std::hash::Hash;
use std::net::Ipv4Addr;

use serde_json::{Value, json};

use crate::controller::{integration_site_context, require_uuid};
use crate::integration_types::{AclRuleCreateUpdate, AclRuleResponse};
use crate::model::{AclAction, AclRuleType, EntityId, MacAddress};
use crate::{
    AclDeviceFilter, AclEndpoint, ChangePreview, Controller, CoreError, CreateAclRuleRequest,
    UpdateAclRuleRequest,
};

impl Controller {
    /// Build the exact ACL POST body without making a request.
    pub fn preview_acl_create(req: CreateAclRuleRequest) -> Result<ChangePreview, CoreError> {
        Ok(ChangePreview {
            before: None,
            after: json!(create(req)?),
        })
    }

    /// Read the current rule and apply the same changes as a PUT without writing.
    pub async fn preview_acl_update(
        &self,
        id: &EntityId,
        update: UpdateAclRuleRequest,
    ) -> Result<ChangePreview, CoreError> {
        let uuid = require_uuid(id)?;
        let (ic, site) = integration_site_context(self, "preview_acl_update").await?;
        let mut body = replacement(ic.get_acl_rule(&site, &uuid).await?);
        let before = Some(json!(body));
        apply(&mut body, update)?;
        Ok(ChangePreview {
            before,
            after: json!(body),
        })
    }
}

fn invalid(message: &str) -> CoreError {
    CoreError::ValidationFailed {
        message: message.into(),
    }
}

fn rule_type(kind: AclRuleType) -> &'static str {
    match kind {
        AclRuleType::Ipv4 => "IPV4",
        AclRuleType::Mac => "MAC",
    }
}

fn action_name(action: AclAction) -> &'static str {
    match action {
        AclAction::Allow => "ALLOW",
        AclAction::Block => "BLOCK",
    }
}

pub(in crate::controller) fn create(
    req: CreateAclRuleRequest,
) -> Result<AclRuleCreateUpdate, CoreError> {
    let mut body = AclRuleCreateUpdate {
        name: req.name,
        rule_type: rule_type(req.rule_type).into(),
        action: action_name(req.action).into(),
        enabled: req.enabled,
        description: req.description,
        source_filter: None,
        destination_filter: None,
        enforcing_device_filter: None,
        extra: std::collections::HashMap::new(),
    };
    apply(
        &mut body,
        UpdateAclRuleRequest {
            rule_type: Some(req.rule_type),
            source_filter: req.source_filter,
            destination_filter: req.destination_filter,
            enforcing_device_filter: req.enforcing_device_filter,
            protocol_filter: req.protocol_filter,
            network_id_filter: req.network_id_filter,
            ..Default::default()
        },
    )?;
    Ok(body)
}

pub(in crate::controller) fn replacement(rule: AclRuleResponse) -> AclRuleCreateUpdate {
    AclRuleCreateUpdate {
        name: rule.name,
        rule_type: rule.rule_type,
        action: rule.action,
        enabled: rule.enabled,
        description: rule.description,
        source_filter: rule.source_filter,
        destination_filter: rule.destination_filter,
        enforcing_device_filter: rule.enforcing_device_filter,
        extra: rule.extra,
    }
}

pub(in crate::controller) fn apply(
    body: &mut AclRuleCreateUpdate,
    update: UpdateAclRuleRequest,
) -> Result<(), CoreError> {
    if update == UpdateAclRuleRequest::default() {
        return Err(invalid("ACL update requires at least one change"));
    }
    if update
        .rule_type
        .is_some_and(|kind| rule_type(kind) != body.rule_type)
    {
        return Err(invalid(
            "Cannot change the ACL rule type. Create a new rule instead.",
        ));
    }
    let mac = match body.rule_type.as_str() {
        "IPV4" => false,
        "MAC" => true,
        _ => return Err(invalid("Unsupported ACL rule type")),
    };
    if let Some(name) = update.name {
        body.name = name;
    }
    if body.name.trim().is_empty() {
        return Err(invalid("ACL name cannot be empty"));
    }
    if let Some(action) = update.action {
        body.action = action_name(action).into();
    }
    if let Some(enabled) = update.enabled {
        body.enabled = enabled;
    }
    if let Some(description) = update.description {
        body.description = Some(description);
    }
    if let Some(protocols) = update.protocol_filter {
        if mac || !nonempty_unique(&protocols) {
            return Err(invalid(
                "Protocols require an IPv4 ACL and distinct TCP or UDP values",
            ));
        }
        body.extra.insert("protocolFilter".into(), json!(protocols));
    }
    if let Some(network) = update.network_id_filter {
        if !mac {
            return Err(invalid(
                "Only MAC ACL rules accept --network. Use --source-network or --destination-network for IPv4.",
            ));
        }
        body.extra.insert("networkIdFilter".into(), json!(network));
    }
    if mac
        && !body
            .extra
            .get("networkIdFilter")
            .is_some_and(Value::is_string)
    {
        return Err(invalid("MAC ACL rules require --network (networkIdFilter)"));
    }
    if let Some(ref devices) = update.enforcing_device_filter {
        let AclDeviceFilter::Devices { device_ids } = devices;
        if !nonempty_unique(device_ids) {
            return Err(invalid("The ACL device filter needs distinct device UUIDs"));
        }
        merge_fields(&mut body.enforcing_device_filter, json!(devices))?;
    }
    edit_endpoint(
        &mut body.source_filter,
        update.source_filter,
        update.source_ports,
        mac,
    )?;
    edit_endpoint(
        &mut body.destination_filter,
        update.destination_filter,
        update.destination_ports,
        mac,
    )
}

fn nonempty_unique<T: Eq + Hash>(items: &[T]) -> bool {
    !items.is_empty() && items.iter().collect::<HashSet<_>>().len() == items.len()
}

fn validate_ports(ports: &[u16]) -> Result<(), CoreError> {
    if ports.contains(&0) || !nonempty_unique(ports) {
        return Err(invalid(
            "ACL ports must be distinct integers from 1 to 65535",
        ));
    }
    Ok(())
}

fn ipv4_or_subnet(value: &str) -> bool {
    let ip = if let Some((address, prefix)) = value.split_once('/') {
        if !prefix.parse::<u8>().is_ok_and(|n| n <= 32) {
            return false;
        }
        address
    } else {
        value
    };
    ip.parse::<Ipv4Addr>().is_ok()
}

fn validate_endpoint(endpoint: &AclEndpoint, mac: bool) -> Result<(), CoreError> {
    if mac != matches!(endpoint, AclEndpoint::MacAddresses { .. }) {
        return Err(invalid(
            "ACL endpoint does not match the rule type. Use MAC addresses for MAC rules and networks, IPv4 addresses or ports for IPv4 rules.",
        ));
    }
    let ports = match endpoint {
        AclEndpoint::Networks {
            network_ids,
            port_filter,
        } => {
            if !nonempty_unique(network_ids) {
                return Err(invalid("ACL networks must be distinct network UUIDs"));
            }
            port_filter
        }
        AclEndpoint::IpAddressesOrSubnets {
            ip_addresses_or_subnets: addresses,
            port_filter,
        } => {
            if addresses.is_empty() || !addresses.iter().all(|s| ipv4_or_subnet(s)) {
                return Err(invalid("An IPv4 ACL needs valid IPv4 addresses or subnets"));
            }
            port_filter
        }
        AclEndpoint::Ports { port_filter } => return validate_ports(port_filter),
        AclEndpoint::MacAddresses {
            mac_addresses,
            prefix_length,
        } => {
            if mac_addresses.is_empty()
                || mac_addresses
                    .iter()
                    .any(|m| MacAddress::try_new(m).is_err())
            {
                return Err(invalid("A MAC endpoint needs valid MAC addresses"));
            }
            if prefix_length.is_some_and(|n| !(1..=48).contains(&n)) {
                return Err(invalid("MAC prefixLength must be from 1 to 48"));
            }
            return Ok(());
        }
    };
    if let Some(ports) = ports {
        validate_ports(ports)?;
    }
    Ok(())
}

fn edit_endpoint(
    current: &mut Option<Value>,
    endpoint: Option<AclEndpoint>,
    ports: Option<Vec<u16>>,
    mac: bool,
) -> Result<(), CoreError> {
    match (endpoint, ports) {
        (None, None) => Ok(()),
        (Some(_), Some(_)) => Err(invalid(
            "Specify ports inside the endpoint or separately, not both",
        )),
        (None, Some(ports)) => {
            if mac {
                return Err(invalid("MAC ACL rules cannot filter ports"));
            }
            validate_ports(&ports)?;
            if let Some(value) = current {
                if !matches!(
                    value["type"].as_str(),
                    Some("NETWORKS" | "IP_ADDRESSES_OR_SUBNETS" | "PORTS")
                ) {
                    return Err(invalid("Cannot edit ports on an unknown ACL endpoint"));
                }
                value["portFilter"] = json!(ports);
            } else {
                *current = Some(json!(AclEndpoint::Ports { port_filter: ports }));
            }
            Ok(())
        }
        (Some(endpoint), None) => {
            validate_endpoint(&endpoint, mac)?;
            if let Some(old) = current {
                // Ports survive an address edit. A MAC prefix belongs to
                // the old addresses and must never widen the new match.
                let fields = old
                    .as_object_mut()
                    .ok_or_else(|| invalid("Cannot edit a malformed ACL filter"))?;
                match fields.get("type").and_then(Value::as_str) {
                    Some("NETWORKS") => fields.remove("networkIds"),
                    Some("IP_ADDRESSES_OR_SUBNETS") => fields.remove("ipAddressesOrSubnets"),
                    Some("MAC_ADDRESSES") => {
                        fields.remove("prefixLength");
                        fields.remove("macAddresses")
                    }
                    Some("PORTS") => None,
                    _ => return Err(invalid("Cannot replace an unknown ACL endpoint")),
                };
            }
            merge_fields(current, json!(endpoint))
        }
    }
}

fn merge_fields(current: &mut Option<Value>, replacement: Value) -> Result<(), CoreError> {
    let Some(old) = current else {
        *current = Some(replacement);
        return Ok(());
    };
    let (Value::Object(fields), Value::Object(new)) = (old, replacement) else {
        return Err(invalid("Cannot edit a malformed ACL filter"));
    };
    fields.extend(new);
    Ok(())
}
