use crate::command::{Command, CommandResult};
use crate::controller::payloads::acl;
use crate::core_error::CoreError;

use super::super::{CommandContext, accepted, require_integration, require_uuid};
use super::{ensure_reordered, same_order};

pub(super) async fn route(ctx: &CommandContext, cmd: Command) -> Result<CommandResult, CoreError> {
    let integration = ctx.integration.as_ref();
    let site_id = ctx.site_id;

    match cmd {
        Command::CreateAclRule(req) => {
            let (ic, sid) = require_integration(integration, site_id, "CreateAclRule")?;
            let body = acl::create(req)?;
            Ok(accepted(ic.create_acl_rule(&sid, &body).await)?
                .map_or(CommandResult::Ok, |created| {
                    CommandResult::AclRule(created.into())
                }))
        }
        Command::UpdateAclRule { id, update } => {
            let (ic, sid) = require_integration(integration, site_id, "UpdateAclRule")?;
            let uuid = require_uuid(&id)?;
            let mut body = acl::replacement(ic.get_acl_rule(&sid, &uuid).await?);
            acl::apply(&mut body, update)?;
            ic.update_acl_rule(&sid, &uuid, &body).await?;
            Ok(CommandResult::Ok)
        }
        Command::DeleteAclRule { id } => {
            let (ic, sid) = require_integration(integration, site_id, "DeleteAclRule")?;
            let uuid = require_uuid(&id)?;
            ic.delete_acl_rule(&sid, &uuid).await?;
            Ok(CommandResult::Ok)
        }
        Command::ReorderAclRules { ordered_ids } => {
            let (ic, sid) = require_integration(integration, site_id, "ReorderAclRules")?;
            let uuids: Result<Vec<uuid::Uuid>, _> = ordered_ids.iter().map(require_uuid).collect();
            let body = crate::integration_types::AclRuleOrdering {
                ordered_acl_rule_ids: uuids?,
            };
            let kept = ic.set_acl_rule_ordering(&sid, &body).await?;
            ensure_reordered(same_order(
                &body.ordered_acl_rule_ids,
                &kept.ordered_acl_rule_ids,
            ))?;
            Ok(CommandResult::Ok)
        }
        _ => unreachable!("acl::route received non-acl command"),
    }
}
