use unifly_api::{Command as CoreCommand, Controller, EntityId};

use crate::cli::args::{AclArgs, AclCommand, GlobalOpts};
use crate::cli::commands::util;
use crate::cli::error::CliError;
use crate::cli::output;

use super::render::{acl_row, detail, render_reorder_ids};
use super::request::{build_acl_create_request, build_acl_update_request};

#[allow(clippy::too_many_lines)]
pub(super) async fn handle(
    controller: &Controller,
    args: AclArgs,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    util::ensure_integration_access(controller, "acl").await?;

    let painter = output::Painter::new(global);

    match args.command {
        AclCommand::List(list) => {
            let all = controller.fetch_acl_rules().await?;
            let snapshot = util::apply_list_args(util::order::acl_rules(&all), &list, global.quiet);
            let out = output::render_list(
                &global.output,
                &snapshot,
                |rule| acl_row(rule, &painter),
                |rule| rule.id.to_string(),
            );
            output::print_output(&out, global.quiet)?;
            Ok(())
        }

        AclCommand::Get { id } => {
            let snapshot = controller.fetch_acl_rules().await?;
            let rule = util::lookup::resolve(snapshot.as_slice(), &id)?;
            let out =
                output::render_single(&global.output, rule, detail, |rule| rule.id.to_string());
            output::print_output(&out, global.quiet)?;
            Ok(())
        }

        AclCommand::Create(args) => {
            let dry_run = args.dry_run;
            let req = build_acl_create_request(args)?;
            if dry_run {
                let preview = Controller::preview_acl_create(req)?;
                output::print_output(&util::render_change_preview(&preview, global), global.quiet)?;
                return Ok(());
            }
            let result = controller.execute(CoreCommand::CreateAclRule(req)).await?;
            if let unifly_api::CommandResult::AclRule(rule) = result {
                let rule = std::sync::Arc::new(rule);
                let out = crate::cli::output::render_single(
                    &global.output,
                    &rule,
                    super::render::detail,
                    |r| r.id.to_string(),
                );
                crate::cli::output::print_after_write(&out, global.quiet);
            } else {
                crate::cli::output::warn_unrenderable_create(global.quiet);
            }
            if !global.quiet {
                eprintln!("ACL rule created");
            }
            Ok(())
        }

        AclCommand::Update(args) => {
            let dry_run = args.dry_run;
            let id = EntityId::from(args.id);
            let update = build_acl_update_request(args)?;
            if dry_run {
                let preview = controller.preview_acl_update(&id, update).await?;
                output::print_output(&util::render_change_preview(&preview, global), global.quiet)?;
                return Ok(());
            }
            controller
                .execute(CoreCommand::UpdateAclRule { id, update })
                .await?;
            if !global.quiet {
                eprintln!("ACL rule updated");
            }
            Ok(())
        }

        AclCommand::Delete { id } => {
            if !util::confirm(&format!("Delete ACL rule {id}?"), global.yes)? {
                return Ok(());
            }
            controller
                .execute(CoreCommand::DeleteAclRule {
                    id: EntityId::from(id),
                })
                .await?;
            if !global.quiet {
                eprintln!("ACL rule deleted");
            }
            Ok(())
        }

        AclCommand::Reorder { get, set } => {
            if let Some(ids) = set {
                let ordered_ids: Vec<EntityId> = ids.into_iter().map(EntityId::from).collect();
                controller
                    .execute(CoreCommand::ReorderAclRules { ordered_ids })
                    .await?;
                if !global.quiet {
                    eprintln!("ACL rule order updated");
                }
            } else {
                let _ = get;
                let ordering = controller.get_acl_rule_ordering().await?;
                let ids = ordering
                    .ordered_acl_rule_ids
                    .into_iter()
                    .map(|id| id.to_string())
                    .collect::<Vec<_>>();
                let out = render_reorder_ids(&global.output, &ids);
                output::print_output(&out, global.quiet)?;
            }
            Ok(())
        }
    }
}
