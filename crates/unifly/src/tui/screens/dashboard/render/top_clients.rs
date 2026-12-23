use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::tui::action::Action;
use crate::tui::screens::events::render::clip;
use crate::tui::theme;
use crate::tui::widgets::bytes_fmt;
use crate::tui::widgets::click::{self, Click};

use super::super::DashboardScreen;
use super::super::focus::Panel;
use super::super::helpers::client_name;
use super::super::standing::traffic;
use super::muted_line;

impl DashboardScreen {
    /// Top Clients panel with proportional traffic bars.
    pub(super) fn render_top_clients(
        &self,
        frame: &mut ratatui::Frame,
        area: ratatui::layout::Rect,
    ) {
        let block = self.panel_block(Panel::TopClients, "Top Clients");
        let inner = block.inner(area);
        frame.render_widget(block, area);

        if self.busiest.is_empty() {
            let why = if self.clients.is_empty() {
                self.empty_text("No clients")
            } else {
                "No client traffic reported"
            };
            frame.render_widget(Paragraph::new(muted_line(why)), inner);
            return;
        }
        let shown = self.busiest.len().min(usize::from(inner.height));
        let ranked = &self.busiest[..shown];

        let max_traffic = ranked.first().map_or(1, |client| traffic(client)).max(1);
        let values: Vec<String> = ranked
            .iter()
            .map(|client| bytes_fmt::fmt_bytes_short(traffic(client)))
            .collect();
        let value_width = values.iter().map(String::len).max().unwrap_or(4);
        let width = usize::from(inner.width);
        // Margin, name, gap, bar, gap, value, margin.
        let name_room = width.saturating_sub(value_width + 4 + 4);
        let name_width = ranked
            .iter()
            .map(|client| Span::raw(client_name(client)).width())
            .max()
            .unwrap_or(8)
            .min(name_room)
            .max(4);
        let bar_width =
            u16::try_from(width.saturating_sub(name_width + value_width + 4)).unwrap_or(0);

        let mut lines = Vec::new();
        for (client, value) in ranked.iter().zip(&values) {
            let name = clip(client_name(client), name_width);
            let padding = name_width.saturating_sub(Span::raw(name.as_str()).width());
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" {name}{} ", " ".repeat(padding)),
                    Style::default().fg(theme::accent_secondary()),
                ),
                Span::styled(
                    bytes_fmt::fmt_traffic_bar(traffic(client), max_traffic, bar_width),
                    Style::default().fg(theme::accent_primary()),
                ),
                Span::styled(
                    format!(" {value:>value_width$}"),
                    Style::default().fg(theme::text_secondary()),
                ),
            ]));
            self.hits.borrow_mut().push(
                click::paragraph_row(inner, lines.len() - 1),
                Click::Action(Action::ShowClient(client.id.clone())),
            );
        }

        frame.render_widget(Paragraph::new(lines), inner);
    }
}
