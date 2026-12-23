//! `vpn connections`: the gateway's live VPN client connections.

use unifly_api::{Command as CoreCommand, Controller, EntityId};

use super::render::{vpn_client_connection_detail, vpn_client_connection_row};
use super::util;
use crate::cli::args::{GlobalOpts, VpnConnectionsArgs, VpnConnectionsCommand};
use crate::cli::error::CliError;
use crate::cli::output;

pub(super) async fn handle(
    controller: &Controller,
    args: VpnConnectionsArgs,
    global: &GlobalOpts,
    painter: &output::Painter,
) -> Result<(), CliError> {
    util::ensure_session_access(controller, "vpn connections").await?;

    match args.command {
        VpnConnectionsCommand::List(list) => {
            let connections = util::apply_list_args(
                controller.list_vpn_client_connections().await?,
                &list,
                global.quiet,
            );
            let out = output::render_list(
                &global.output,
                &connections,
                |connection| vpn_client_connection_row(connection, painter),
                |connection| connection.id.to_string(),
            );
            output::print_output(&out, global.quiet)?;
            Ok(())
        }
        VpnConnectionsCommand::Get { id } => {
            let connection = controller.get_vpn_client_connection(&id).await?;
            let out = output::render_single(
                &global.output,
                &connection,
                vpn_client_connection_detail,
                |connection| connection.id.to_string(),
            );
            output::print_output(&out, global.quiet)?;
            Ok(())
        }
        VpnConnectionsCommand::Restart { id } => {
            if !util::confirm(&format!("Restart VPN connection {id}?"), global.yes)? {
                return Ok(());
            }
            controller
                .execute(CoreCommand::RestartVpnClientConnection {
                    id: EntityId::Legacy(id),
                })
                .await?;
            if !global.quiet {
                eprintln!("VPN client connection restarted");
            }
            Ok(())
        }
    }
}
