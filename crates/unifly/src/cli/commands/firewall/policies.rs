use std::sync::Arc;

use tabled::Tabled;
use unifly_api::model::FirewallPolicy;
use unifly_api::{
    Command as CoreCommand, Controller, CreateFirewallPolicyRequest, EntityId,
    UpdateFirewallPolicyRequest,
};

use crate::cli::args::{FirewallPoliciesCommand, GlobalOpts, OutputFormat};
use crate::cli::error::CliError;
use crate::cli::output;

use super::shared::{
    CreatePolicyInput, PolicyFilterInput, UpdatePolicyInput, map_fw_action, parse_reorder_zone_pair,
};
use super::util;

#[derive(Tabled)]
struct PolicyRow {
    #[tabled(rename = "ID")]
    id: String,
    #[tabled(rename = "Name")]
    name: String,
    #[tabled(rename = "Action")]
    action: String,
    #[tabled(rename = "Enabled")]
    enabled: String,
    #[tabled(rename = "Source")]
    source: String,
    #[tabled(rename = "Destination")]
    destination: String,
}

fn policy_row(policy: &Arc<FirewallPolicy>, painter: &output::Painter) -> PolicyRow {
    let source = policy
        .source_summary
        .as_deref()
        .or_else(|| policy.source.zone_id.as_ref().map(|_| "zone-only"))
        .unwrap_or("-");
    let destination = policy
        .destination_summary
        .as_deref()
        .or_else(|| policy.destination.zone_id.as_ref().map(|_| "zone-only"))
        .unwrap_or("-");

    PolicyRow {
        id: painter.id(&policy.id.to_string()),
        name: painter.name(&policy.name),
        action: painter.action(&format!("{:?}", policy.action)),
        enabled: painter.enabled(policy.enabled),
        source: painter.muted(source),
        destination: painter.muted(destination),
    }
}

fn policy_detail(policy: &Arc<FirewallPolicy>) -> String {
    let mut lines = vec![
        format!("ID:          {}", policy.id),
        format!("Name:        {}", policy.name),
        format!(
            "Description: {}",
            policy.description.as_deref().unwrap_or("-")
        ),
        format!("Enabled:     {}", policy.enabled),
        format!("Action:      {:?}", policy.action),
        format!("IP Version:  {:?}", policy.ip_version),
        format!(
            "Src Zone:    {}",
            policy
                .source
                .zone_id
                .as_ref()
                .map_or_else(|| "-".into(), ToString::to_string)
        ),
    ];
    if let Some(filter) = &policy.source.filter {
        lines.push(format!("Src Filter:  {}", filter.summary()));
    }
    lines.push(format!(
        "Dst Zone:    {}",
        policy
            .destination
            .zone_id
            .as_ref()
            .map_or_else(|| "-".into(), ToString::to_string)
    ));
    if let Some(filter) = &policy.destination.filter {
        lines.push(format!("Dst Filter:  {}", filter.summary()));
    }
    lines.push(format!(
        "States:      {}",
        if policy.connection_states.is_empty() {
            "any".into()
        } else {
            policy.connection_states.join(", ")
        }
    ));
    lines.push(format!("Logging:     {}", policy.logging_enabled));
    if let Some(report_flow_enabled) = policy.report_flow_enabled {
        lines.push(format!("Report Flow: {report_flow_enabled}"));
    }
    lines.join("\n")
}

#[allow(clippy::too_many_lines)]
pub(super) async fn handle(
    controller: &Controller,
    cmd: FirewallPoliciesCommand,
    global: &GlobalOpts,
    painter: &output::Painter,
) -> Result<(), CliError> {
    match cmd {
        FirewallPoliciesCommand::List(list) => {
            let (policies, zones) = tokio::try_join!(
                controller.fetch_firewall_policies(),
                controller.fetch_firewall_zones()
            )?;
            let all = util::order::firewall_policies(&policies, &zones);
            let snapshot = util::apply_list_args(all, &list, global.quiet);
            let out = output::render_list(
                &global.output,
                &snapshot,
                |policy| policy_row(policy, painter),
                |policy| policy.id.to_string(),
            );
            output::print_output(&out, global.quiet);
            Ok(())
        }

        FirewallPoliciesCommand::Get { id } => {
            let snapshot = controller.fetch_firewall_policies().await?;
            let policy = util::lookup::resolve(snapshot.as_slice(), &id)?;
            let out = output::render_single(&global.output, policy, policy_detail, |policy| {
                policy.id.to_string()
            });
            output::print_output(&out, global.quiet);
            Ok(())
        }

        FirewallPoliciesCommand::Create {
            from_file,
            name,
            action,
            source_zone,
            dest_zone,
            enabled,
            description,
            logging,
            allow_return_traffic,
            report_flow_enabled,
            src_network,
            src_ip,
            src_port,
            dst_network,
            dst_ip,
            dst_port,
            src_port_group,
            dst_port_group,
            src_address_group,
            dst_address_group,
            states,
            ip_version,
            after_system,
        } => {
            handle_create(
                controller,
                global,
                from_file,
                name,
                action,
                source_zone,
                dest_zone,
                enabled,
                description,
                logging,
                allow_return_traffic,
                report_flow_enabled,
                src_network,
                src_ip,
                src_port,
                dst_network,
                dst_ip,
                dst_port,
                src_port_group,
                dst_port_group,
                src_address_group,
                dst_address_group,
                states,
                ip_version,
                after_system,
            )
            .await
        }

        FirewallPoliciesCommand::Update {
            id,
            allow_return_traffic,
            report_flow_enabled,
            from_file,
            src_network,
            src_ip,
            src_port,
            dst_network,
            dst_ip,
            dst_port,
            src_port_group,
            dst_port_group,
            src_address_group,
            dst_address_group,
            states,
            ip_version,
        } => {
            handle_update(
                controller,
                global,
                id,
                allow_return_traffic,
                report_flow_enabled,
                from_file,
                src_network,
                src_ip,
                src_port,
                dst_network,
                dst_ip,
                dst_port,
                src_port_group,
                dst_port_group,
                src_address_group,
                dst_address_group,
                states,
                ip_version,
            )
            .await
        }

        FirewallPoliciesCommand::Patch {
            id,
            enabled,
            logging,
            report_flow_enabled,
        } => {
            handle_patch(
                controller,
                global,
                id,
                enabled,
                logging,
                report_flow_enabled,
            )
            .await
        }

        FirewallPoliciesCommand::Delete { id } => {
            if !util::confirm(&format!("Delete firewall policy {id}?"), global.yes)? {
                return Ok(());
            }

            controller
                .execute(CoreCommand::DeleteFirewallPolicy {
                    id: EntityId::from(id.clone()),
                })
                .await?;
            if !global.quiet {
                eprintln!("Firewall policy deleted");
            }
            Ok(())
        }

        FirewallPoliciesCommand::Reorder {
            source_zone,
            dest_zone,
            get,
            set,
            after_system,
        } => {
            let zone_pair =
                parse_reorder_zone_pair(Some(source_zone.as_str()), Some(dest_zone.as_str()))?;

            if let Some(ids) = set {
                let new_ids = ids
                    .into_iter()
                    .map(|s| match EntityId::from(s.clone()) {
                        id @ EntityId::Uuid(_) => Ok(id),
                        EntityId::Legacy(_) => Err(CliError::Validation {
                            field: "set".into(),
                            reason: format!("\"{s}\" is not a valid policy UUID"),
                        }),
                    })
                    .collect::<Result<Vec<EntityId>, _>>()?;
                let ordering = controller
                    .get_firewall_policy_ordering(&zone_pair.0, &zone_pair.1)
                    .await?;
                let preserved: Vec<EntityId> = if after_system {
                    ordering
                        .before_system_defined
                        .into_iter()
                        .map(EntityId::Uuid)
                        .collect()
                } else {
                    ordering
                        .after_system_defined
                        .into_iter()
                        .map(EntityId::Uuid)
                        .collect()
                };

                // A policy can only live in one half of the ordering at a
                // time. If the user names an ID that's currently in the
                // opposite half, treat it as a *move*: drop it from the
                // preserved list so it ends up only in the target half.
                // Reporting the move keeps the behavior visible.
                let new_ids_set: std::collections::HashSet<&EntityId> = new_ids.iter().collect();
                let preserved_len = preserved.len();
                let preserved: Vec<EntityId> = preserved
                    .into_iter()
                    .filter(|id| !new_ids_set.contains(id))
                    .collect();
                let moved = preserved_len - preserved.len();
                if moved > 0 && !global.quiet {
                    let from_side = if after_system {
                        "before-system"
                    } else {
                        "after-system"
                    };
                    let plural = if moved == 1 { "y" } else { "ies" };
                    eprintln!("Moved {moved} polic{plural} from {from_side} into the new ordering");
                }

                let (before_system_ids, after_system_ids) = if after_system {
                    (preserved, new_ids)
                } else {
                    (new_ids, preserved)
                };
                controller
                    .execute(CoreCommand::ReorderFirewallPolicies {
                        zone_pair,
                        before_system_ids,
                        after_system_ids,
                    })
                    .await?;
                if !global.quiet {
                    eprintln!("Firewall policy order updated");
                }
            } else {
                let _ = get;
                let ordering = controller
                    .get_firewall_policy_ordering(&zone_pair.0, &zone_pair.1)
                    .await?;
                let out = match &global.output {
                    OutputFormat::Table | OutputFormat::Plain => {
                        let before = ordering
                            .before_system_defined
                            .iter()
                            .map(|id| format!("  - {id}"))
                            .collect::<Vec<_>>()
                            .join("\n");
                        let after = ordering
                            .after_system_defined
                            .iter()
                            .map(|id| format!("  - {id}"))
                            .collect::<Vec<_>>()
                            .join("\n");
                        format!(
                            "Before System Defined:\n{}\n\nAfter System Defined:\n{}",
                            if before.is_empty() {
                                "  (none)"
                            } else {
                                &before
                            },
                            if after.is_empty() { "  (none)" } else { &after }
                        )
                    }
                    OutputFormat::Json => {
                        serde_json::to_string_pretty(&ordering).unwrap_or_default()
                    }
                    OutputFormat::JsonCompact => {
                        serde_json::to_string(&ordering).unwrap_or_default()
                    }
                    OutputFormat::Yaml => output::render_yaml(&ordering),
                };
                output::print_output(&out, global.quiet);
            }

            Ok(())
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
async fn handle_create(
    controller: &Controller,
    global: &GlobalOpts,
    from_file: Option<std::path::PathBuf>,
    name: Option<String>,
    action: Option<crate::cli::args::FirewallAction>,
    source_zone: Option<String>,
    dest_zone: Option<String>,
    enabled: bool,
    description: Option<String>,
    logging: bool,
    allow_return_traffic: Option<bool>,
    report_flow_enabled: Option<bool>,
    src_network: Option<Vec<String>>,
    src_ip: Option<Vec<String>>,
    src_port: Option<Vec<String>>,
    dst_network: Option<Vec<String>>,
    dst_ip: Option<Vec<String>>,
    dst_port: Option<Vec<String>>,
    src_port_group: Option<String>,
    dst_port_group: Option<String>,
    src_address_group: Option<String>,
    dst_address_group: Option<String>,
    states: Option<Vec<String>>,
    ip_version: Option<String>,
    after_system: bool,
) -> Result<(), CliError> {
    let req = build_create_request(
        controller,
        from_file,
        name,
        action,
        source_zone,
        dest_zone,
        enabled,
        description,
        logging,
        allow_return_traffic,
        report_flow_enabled,
        src_network,
        src_ip,
        src_port,
        dst_network,
        dst_ip,
        dst_port,
        src_port_group,
        dst_port_group,
        src_address_group,
        dst_address_group,
        states,
        ip_version,
    )
    .await?;

    // allow_return_traffic is only valid for Allow actions — reject if explicitly set
    if req.action != unifly_api::model::FirewallAction::Allow
        && req.allow_return_traffic == Some(true)
    {
        return Err(CliError::Validation {
            field: "allow_return_traffic".into(),
            reason: format!(
                "allow_return_traffic is not supported for {:?} actions (only Allow)",
                req.action
            ),
        });
    }

    let source_zone_id = req.source_zone_id.clone();
    let destination_zone_id = req.destination_zone_id.clone();

    let result = controller
        .execute(CoreCommand::CreateFirewallPolicy(req))
        .await?;

    let created = match result {
        unifly_api::CommandResult::FirewallPolicy(policy) => Some(std::sync::Arc::new(policy)),
        _ => None,
    };
    let created_id = created.as_ref().map(|policy| policy.id.clone());

    let reorder_err = match (after_system, created_id.clone()) {
        (true, Some(id)) => {
            move_policy_after_system(controller, id, source_zone_id, destination_zone_id)
                .await
                .err()
        }
        _ => None,
    };

    if let Some(policy) = &created {
        let out = crate::cli::output::render_single(&global.output, policy, policy_detail, |p| {
            p.id.to_string()
        });
        crate::cli::output::print_output(&out, global.quiet);
    } else {
        crate::cli::output::warn_unrenderable_create(global.quiet);
    }

    report_create_outcome(
        global,
        after_system,
        reorder_err.as_ref(),
        created_id.map(|id| id.to_string()).as_deref(),
    );
    Ok(())
}

/// Construct a `CreateFirewallPolicyRequest` from either a `--from-file`
/// payload or the CLI-flag inputs, normalizing CLI-only filter shorthands
/// before building the public API request.
#[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
async fn build_create_request(
    controller: &Controller,
    from_file: Option<std::path::PathBuf>,
    name: Option<String>,
    action: Option<crate::cli::args::FirewallAction>,
    source_zone: Option<String>,
    dest_zone: Option<String>,
    enabled: bool,
    description: Option<String>,
    logging: bool,
    allow_return_traffic: Option<bool>,
    report_flow_enabled: Option<bool>,
    src_network: Option<Vec<String>>,
    src_ip: Option<Vec<String>>,
    src_port: Option<Vec<String>>,
    dst_network: Option<Vec<String>>,
    dst_ip: Option<Vec<String>>,
    dst_port: Option<Vec<String>>,
    src_port_group: Option<String>,
    dst_port_group: Option<String>,
    src_address_group: Option<String>,
    dst_address_group: Option<String>,
    states: Option<Vec<String>>,
    ip_version: Option<String>,
) -> Result<CreateFirewallPolicyRequest, CliError> {
    if let Some(path) = from_file.as_ref() {
        let mut input: CreatePolicyInput = serde_json::from_value(util::read_json_file(path)?)?;
        input.filters.resolve_inline_filters()?;
        resolve_policy_refs(controller, &mut input.filters).await?;
        Ok(input.into_request())
    } else {
        let mut filters = PolicyFilterInput::from_cli(
            src_network,
            src_ip,
            src_port,
            dst_network,
            dst_ip,
            dst_port,
            src_port_group,
            dst_port_group,
            src_address_group,
            dst_address_group,
        )?;
        resolve_policy_refs(controller, &mut filters).await?;
        let (source_filter, destination_filter) = filters.into_filters();
        Ok(CreateFirewallPolicyRequest {
            name: name.unwrap_or_default(),
            action: action
                .as_ref()
                .map_or(unifly_api::model::FirewallAction::Block, map_fw_action),
            source_zone_id: EntityId::from(source_zone.unwrap_or_default()),
            destination_zone_id: EntityId::from(dest_zone.unwrap_or_default()),
            enabled,
            logging_enabled: logging,
            allow_return_traffic,
            report_flow_enabled,
            description,
            ip_version,
            connection_states: states,
            source_filter,
            destination_filter,
        })
    }
}

async fn resolve_policy_refs(
    controller: &Controller,
    filters: &mut PolicyFilterInput,
) -> Result<(), CliError> {
    filters.resolve_network_refs(controller)?;
    if filters.has_group_refs() {
        util::ensure_session_access(controller, "firewall policy with group references").await?;
        filters.resolve_group_refs(controller)?;
    }
    Ok(())
}

fn report_create_outcome(
    global: &GlobalOpts,
    after_system: bool,
    reorder_err: Option<&CliError>,
    created_id: Option<&str>,
) {
    if global.quiet {
        return;
    }
    match (after_system, reorder_err, created_id) {
        (true, Some(err), Some(id)) => {
            eprintln!(
                "Firewall policy created (id {id}); reorder after system-defined rules failed: {err}"
            );
            eprintln!(
                "Use `unifly firewall policies reorder --source-zone <ID> --dest-zone <ID> --set ... --after-system` to retry."
            );
        }
        (true, Some(err), None) => {
            eprintln!("Firewall policy created; reorder after system-defined rules failed: {err}");
        }
        (true, None, _) => eprintln!("Firewall policy created (after system-defined rules)"),
        (false, _, _) => eprintln!("Firewall policy created"),
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_update(
    controller: &Controller,
    global: &GlobalOpts,
    id: String,
    allow_return_traffic: Option<bool>,
    report_flow_enabled: Option<bool>,
    from_file: Option<std::path::PathBuf>,
    src_network: Option<Vec<String>>,
    src_ip: Option<Vec<String>>,
    src_port: Option<Vec<String>>,
    dst_network: Option<Vec<String>>,
    dst_ip: Option<Vec<String>>,
    dst_port: Option<Vec<String>>,
    src_port_group: Option<String>,
    dst_port_group: Option<String>,
    src_address_group: Option<String>,
    dst_address_group: Option<String>,
    states: Option<Vec<String>>,
    ip_version: Option<String>,
) -> Result<(), CliError> {
    if from_file.is_none()
        && allow_return_traffic.is_none()
        && report_flow_enabled.is_none()
        && src_network.is_none()
        && src_ip.is_none()
        && src_port.is_none()
        && dst_network.is_none()
        && dst_ip.is_none()
        && dst_port.is_none()
        && src_port_group.is_none()
        && dst_port_group.is_none()
        && src_address_group.is_none()
        && dst_address_group.is_none()
        && states.is_none()
        && ip_version.is_none()
    {
        return Err(CliError::Validation {
            field: "update".into(),
            reason: "at least one update flag or --from-file is required".into(),
        });
    }

    let update = if let Some(path) = from_file.as_ref() {
        let mut input: UpdatePolicyInput = serde_json::from_value(util::read_json_file(path)?)?;
        input.filters.resolve_inline_filters()?;
        resolve_policy_refs(controller, &mut input.filters).await?;
        input.into_request()
    } else {
        let mut filters = PolicyFilterInput::from_cli(
            src_network,
            src_ip,
            src_port,
            dst_network,
            dst_ip,
            dst_port,
            src_port_group,
            dst_port_group,
            src_address_group,
            dst_address_group,
        )?;
        resolve_policy_refs(controller, &mut filters).await?;
        let (source_filter, destination_filter) = filters.into_filters();
        UpdateFirewallPolicyRequest {
            allow_return_traffic,
            report_flow_enabled,
            source_filter,
            destination_filter,
            connection_states: states,
            ip_version,
            ..UpdateFirewallPolicyRequest::default()
        }
    };

    // Mirror the create-side validation: `allow_return_traffic` only
    // applies to Allow actions. We can only enforce this when the update
    // also names the new action (CLI never passes --action on update,
    // but `--from-file` payloads can). Without this, the field flows
    // through and the server-side handler silently drops it for
    // non-Allow actions, leaving the user with no feedback.
    if let (Some(action), Some(true)) = (update.action, update.allow_return_traffic)
        && action != unifly_api::model::FirewallAction::Allow
    {
        return Err(CliError::Validation {
            field: "allow_return_traffic".into(),
            reason: format!(
                "allow_return_traffic is not supported for {action:?} actions (only Allow)"
            ),
        });
    }

    controller
        .execute(CoreCommand::UpdateFirewallPolicy {
            id: EntityId::from(id),
            update,
        })
        .await?;
    if !global.quiet {
        eprintln!("Firewall policy updated");
    }
    Ok(())
}

/// Move a newly created firewall policy from "Before System Defined" to
/// "After System Defined" in the zone-pair ordering.
async fn move_policy_after_system(
    controller: &Controller,
    created_id: EntityId,
    source_zone_id: EntityId,
    destination_zone_id: EntityId,
) -> Result<(), CliError> {
    let mut ordering = controller
        .get_firewall_policy_ordering(&source_zone_id, &destination_zone_id)
        .await?;
    if let EntityId::Uuid(uuid) = &created_id {
        ordering.before_system_defined.retain(|id| id != uuid);
        ordering.after_system_defined.push(*uuid);
    }
    controller
        .execute(CoreCommand::ReorderFirewallPolicies {
            zone_pair: (source_zone_id, destination_zone_id),
            before_system_ids: ordering
                .before_system_defined
                .into_iter()
                .map(EntityId::Uuid)
                .collect(),
            after_system_ids: ordering
                .after_system_defined
                .into_iter()
                .map(EntityId::Uuid)
                .collect(),
        })
        .await?;
    Ok(())
}

async fn handle_patch(
    controller: &Controller,
    global: &GlobalOpts,
    id: String,
    enabled: Option<bool>,
    logging: Option<bool>,
    report_flow_enabled: Option<bool>,
) -> Result<(), CliError> {
    if enabled.is_none() && logging.is_none() && report_flow_enabled.is_none() {
        return Err(CliError::Validation {
            field: "patch".into(),
            reason: "at least one of --enabled, --logging, or --report-flow is required".into(),
        });
    }
    controller
        .execute(CoreCommand::PatchFirewallPolicy {
            id: EntityId::from(id),
            enabled,
            logging,
            report_flow_enabled,
        })
        .await?;
    if !global.quiet {
        let mut parts = Vec::new();
        if let Some(enabled) = enabled {
            parts.push(if enabled { "enabled" } else { "disabled" });
        }
        if let Some(logging) = logging {
            parts.push(if logging {
                "logging enabled"
            } else {
                "logging disabled"
            });
        }
        if let Some(report_flow_enabled) = report_flow_enabled {
            parts.push(if report_flow_enabled {
                "flow reporting enabled"
            } else {
                "flow reporting disabled"
            });
        }
        eprintln!("Firewall policy {}", parts.join(", "));
    }
    Ok(())
}
