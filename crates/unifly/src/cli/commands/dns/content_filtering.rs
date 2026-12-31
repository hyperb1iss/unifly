use tabled::Tabled;
use unifly_api::Controller;

use crate::cli::args::{ContentFilteringCommand, GlobalOpts};
use crate::cli::commands::traffic_rules;
use crate::cli::error::CliError;
use crate::cli::output;

#[derive(Tabled)]
struct CategoryRow {
    #[tabled(rename = "Category")]
    name: String,
}

pub(super) async fn handle(
    controller: &Controller,
    command: ContentFilteringCommand,
    global: &GlobalOpts,
) -> Result<(), CliError> {
    match command {
        ContentFilteringCommand::Categories => {
            let categories = controller.list_content_filter_categories().await?;
            let p = output::Painter::new(global);
            let out = output::render_list(
                &global.output,
                &categories,
                |name| CategoryRow { name: p.name(name) },
                Clone::clone,
            );
            output::print_output(&out, global.quiet)?;
            Ok(())
        }
        ContentFilteringCommand::Rules(cmd) => traffic_rules::manage(controller, cmd, global).await,
    }
}
