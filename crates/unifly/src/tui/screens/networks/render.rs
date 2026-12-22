mod detail;
mod form;
mod table;

use crossterm::event::KeyCode;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders};

use super::NetworksScreen;
use crate::tui::action::NetworksSubTab;
use crate::tui::theme;
use crate::tui::widgets::click::{ClickLine, Hint};
use crate::tui::widgets::detail_grid::{render_empty, render_panel, split_detail};
use crate::tui::widgets::{sub_tabs, toolbar};

/// Rows a table keeps when the detail panel opens: its header and four
/// entries.
const MIN_TABLE_ROWS: u16 = 5;

impl NetworksScreen {
    pub(super) fn render_screen(&self, frame: &mut Frame, area: Rect) {
        self.hits.borrow_mut().clear();
        let block = Block::default()
            .title(self.title())
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(if self.focused {
                theme::border_focused()
            } else {
                theme::border_default()
            });
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let [bar, body] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(inner);

        let labels = NetworksSubTab::ALL.map(|tab| {
            let name = match tab {
                NetworksSubTab::Networks => "Networks",
                NetworksSubTab::Dns => "DNS",
            };
            format!("{name} ({})", self.list(tab).count_label())
        });
        let active = NetworksSubTab::ALL
            .iter()
            .position(|tab| *tab == self.sub_tab)
            .unwrap_or(0);
        toolbar::render(
            frame,
            bar,
            sub_tabs::sub_tab_strip(&labels.each_ref().map(String::as_str), active),
            ClickLine::default(),
            &mut self.hits.borrow_mut(),
        );

        if self.active().len() == 0 {
            render_empty(frame, body, &self.empty_reason());
        } else {
            self.render_list(frame, body);
        }

        if let Some(form) = &self.form {
            form::render_form(frame, area, form.get(), &mut self.hits.borrow_mut());
        }
    }

    /// The table on show, over the selected entry's detail when it is open.
    fn render_list(&self, frame: &mut Frame, area: Rect) {
        let width = area.width.saturating_sub(2);
        let detail = match self.sub_tab {
            NetworksSubTab::Networks => self
                .networks
                .detailed()
                .map(|network| self.network_detail(network, width)),
            NetworksSubTab::Dns => self
                .dns
                .detailed()
                .map(|record| self.dns_detail(record, width)),
        };
        let (table, panel) = match &detail {
            Some((_, lines)) => split_detail(area, lines.len(), MIN_TABLE_ROWS),
            None => (area, Rect::default()),
        };
        match self.sub_tab {
            NetworksSubTab::Networks => self.render_network_table(frame, table),
            NetworksSubTab::Dns => self.render_dns_table(frame, table),
        }
        if let Some((title, lines)) = detail {
            render_panel(frame, panel, &title, lines);
        }
    }

    /// The screen title, with the search narrowing the list on show.
    fn title(&self) -> Line<'static> {
        let mut spans = vec![Span::styled(" Networks ", theme::title_style())];
        let query = self.active().query();
        if !query.is_empty() {
            spans.push(Span::styled(
                format!("[\"{query}\"] "),
                Style::default().fg(theme::warning()),
            ));
        }
        Line::from(spans)
    }

    /// Why the list on show has nothing in it.
    fn empty_reason(&self) -> String {
        let list = self.active();
        if list.total() > 0 {
            let what = match self.sub_tab {
                NetworksSubTab::Networks => "No network matches",
                NetworksSubTab::Dns => "No DNS record matches",
            };
            return format!("{what} \"{}\" (/ then Esc clears the search)", list.query());
        }
        match self.sub_tab {
            NetworksSubTab::Networks => self.networks_empty_reason(),
            NetworksSubTab::Dns => self.dns_empty_reason(),
        }
        .to_owned()
    }

    /// What the status bar offers: what works on the selected entry,
    /// behind the way into its detail or out of it. A form has the
    /// keyboard while it is open and shows its own keys.
    pub(super) fn status_hints(&self) -> Vec<(u8, Hint)> {
        if self.form.is_some() {
            return Vec::new();
        }
        let list = self.active();
        let mut hints = Vec::new();
        if list.len() > 0 && !list.detail_open() {
            hints.push((0, Hint::button("Enter", "detail", KeyCode::Enter)));
        }
        hints.extend(match self.sub_tab {
            NetworksSubTab::Networks => self.network_hints(),
            NetworksSubTab::Dns => self.dns_hints(),
        });
        if list.detail_open() {
            hints.push((0, Hint::button("Esc", "close", KeyCode::Esc)));
        }
        hints
    }
}
