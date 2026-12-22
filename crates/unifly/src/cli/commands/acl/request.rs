use unifly_api::model::{AclAction as Action, AclRuleType as Kind};
use unifly_api::{
    AclDeviceFilter, AclEndpoint, AclProtocol, CreateAclRuleRequest, UpdateAclRuleRequest,
};
use uuid::Uuid;

use crate::cli::args::{AclAction, AclCreateArgs, AclRuleType, AclScope, AclUpdateArgs};
use crate::cli::commands::util;
use crate::cli::error::CliError;

fn action(action: AclAction) -> Action {
    match action {
        AclAction::Allow => Action::Allow,
        AclAction::Block => Action::Block,
    }
}

// On update a port alone changes the constraint, keeping the address selector.
// On create a port alone is the entire selector.
fn endpoint(
    networks: Option<Vec<Uuid>>,
    ips: Option<Vec<String>>,
    macs: Option<Vec<String>>,
    ports: Option<Vec<u16>>,
    create: bool,
) -> (Option<AclEndpoint>, Option<Vec<u16>>) {
    let filter = if let Some(network_ids) = networks {
        AclEndpoint::Networks {
            network_ids,
            port_filter: ports,
        }
    } else if let Some(ip_addresses_or_subnets) = ips {
        AclEndpoint::IpAddressesOrSubnets {
            ip_addresses_or_subnets,
            port_filter: ports,
        }
    } else if let Some(mac_addresses) = macs {
        AclEndpoint::MacAddresses {
            mac_addresses,
            prefix_length: None,
        }
    } else if create {
        return (
            ports.map(|port_filter| AclEndpoint::Ports { port_filter }),
            None,
        );
    } else {
        return (None, ports);
    };
    (Some(filter), None)
}

fn scope(args: AclScope, create: bool) -> UpdateAclRuleRequest {
    let (source_filter, source_ports) = endpoint(
        args.source_network,
        args.source_ip,
        args.source_mac,
        args.source_port,
        create,
    );
    let (destination_filter, destination_ports) = endpoint(
        args.destination_network,
        args.destination_ip,
        args.destination_mac,
        args.destination_port,
        create,
    );
    UpdateAclRuleRequest {
        source_filter,
        destination_filter,
        source_ports,
        destination_ports,
        protocol_filter: args.protocol.map(|values| {
            values
                .iter()
                .map(|protocol| {
                    if protocol.eq_ignore_ascii_case("TCP") {
                        AclProtocol::Tcp
                    } else {
                        AclProtocol::Udp
                    }
                })
                .collect()
        }),
        network_id_filter: args.network,
        enforcing_device_filter: args
            .device
            .map(|device_ids| AclDeviceFilter::Devices { device_ids }),
        ..Default::default()
    }
}

pub(super) fn build_acl_create_request(
    args: AclCreateArgs,
) -> Result<CreateAclRuleRequest, CliError> {
    if let Some(path) = args.from_file {
        return Ok(serde_json::from_value(util::read_json_file(&path)?)?);
    }
    let (Some(name), Some(kind), Some(acl_action)) = (args.name, args.rule_type, args.action)
    else {
        return Err(CliError::Validation {
            field: "acl".into(),
            reason: "ACL create requires --name, --rule-type and --action".into(),
        });
    };
    let filters = scope(args.scope, true);
    Ok(CreateAclRuleRequest {
        name,
        rule_type: match kind {
            AclRuleType::Ipv4 => Kind::Ipv4,
            AclRuleType::Mac => Kind::Mac,
        },
        action: action(acl_action),
        description: None,
        enabled: true,
        source_filter: filters.source_filter,
        destination_filter: filters.destination_filter,
        enforcing_device_filter: filters.enforcing_device_filter,
        protocol_filter: filters.protocol_filter,
        network_id_filter: filters.network_id_filter,
    })
}

pub(super) fn build_acl_update_request(
    args: AclUpdateArgs,
) -> Result<UpdateAclRuleRequest, CliError> {
    let update = if let Some(path) = args.from_file {
        serde_json::from_value(util::read_json_file(&path)?)?
    } else {
        UpdateAclRuleRequest {
            name: args.name,
            action: args.action.map(action),
            enabled: args.enabled,
            ..scope(args.scope, false)
        }
    };
    if update == UpdateAclRuleRequest::default() {
        return Err(CliError::Validation {
            field: "acl".into(),
            reason: "ACL update requires at least one change".into(),
        });
    }
    Ok(update)
}
