mod detail;
mod form;
mod table;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders};

use super::NetworksScreen;
use super::list::{Cursor, List, Listed};
use crate::tui::action::NetworksSubTab;
use crate::tui::table::{Sheet, marker, place_detail};
use crate::tui::theme;
use crate::tui::widgets::click::{Click, ClickLine, Hint};
use crate::tui::widgets::detail_grid::{render_empty, render_panel};
use crate::tui::widgets::{sub_tabs, toolbar};

/// A row's first cell: the cursor, then the entry's name.
pub(super) fn name_cell(is_selected: bool, on: bool, name: impl Into<String>) -> Line<'static> {
    let name = Line::styled(name.into(), theme::row_name(is_selected));
    let mut line = stepped_back(on || is_selected, name);
    line.spans.insert(0, marker(is_selected));
    line
}

/// A cell as it is, or muted when its row stands for something that is
/// switched off.
pub(super) fn stepped_back(on: bool, cell: impl Into<Line<'static>>) -> Line<'static> {
    let mut line = cell.into();
    if !on {
        line.style = line.style.fg(theme::text_muted());
        for span in &mut line.spans {
            span.style = span.style.fg(theme::text_muted());
        }
    }
    line
}

impl NetworksScreen {
    /// Draw a list's table where its last frame left it, and note where
    /// each row is for clicks.
    pub(super) fn draw_sheet<T: Listed>(
        &self,
        frame: &mut Frame,
        area: Rect,
        list: &List<T>,
        sheet: Sheet<'_>,
    ) {
        let table = sheet.lay_out(area.width).into_table();
        let len = list.len();
        let state = list.scroll.render(frame, table, area, list.state(), len);
        self.hits.borrow_mut().push_table_rows(area, &state, len);
    }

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
                // Read only once the tab is opened, so until then there is
                // no count to give.
                NetworksSubTab::Vpn if !self.vpn.is_loaded() => return "VPN".to_owned(),
                NetworksSubTab::Vpn => "VPN",
                NetworksSubTab::Vouchers => "Vouchers",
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
            self.staleness(),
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

    /// The table on show, with the selected entry's detail when it is open.
    fn render_list(&self, frame: &mut Frame, area: Rect) {
        let detail = |width: u16| match self.sub_tab {
            NetworksSubTab::Networks => self
                .networks
                .detailed()
                .map(|network| self.network_detail(network, width)),
            NetworksSubTab::Dns => self
                .dns
                .detailed()
                .map(|record| self.dns_detail(record, width)),
            NetworksSubTab::Vpn => self
                .vpn
                .list
                .detailed()
                .map(|row| Self::vpn_detail(row, width)),
            NetworksSubTab::Vouchers => self
                .vouchers
                .detailed()
                .map(|voucher| Self::voucher_detail(voucher, width)),
        };
        let list = self.active();
        let rows = u16::try_from(list.len() + 1).unwrap_or(u16::MAX);
        let place = place_detail(area, rows, |width, _| {
            let lines = detail(width.saturating_sub(2)).map_or(0, |(_, lines)| lines.len() + 2);
            u16::try_from(lines).unwrap_or(u16::MAX)
        });
        let table = if list.detail_open() { place.list } else { area };
        match self.sub_tab {
            NetworksSubTab::Networks => self.render_network_table(frame, table),
            NetworksSubTab::Dns => self.render_dns_table(frame, table),
            NetworksSubTab::Vpn => self.render_vpn_table(frame, table),
            NetworksSubTab::Vouchers => self.render_voucher_table(frame, table),
        }
        if let Some((title, lines)) = detail(place.detail.width.saturating_sub(2)) {
            render_panel(frame, place.detail, &title, lines);
        }
    }

    /// A note that what the tab shows is older than the last read, which
    /// failed.
    fn staleness(&self) -> ClickLine<'static, Click> {
        let stale = match self.sub_tab {
            // The status bar tells when these are not read: no refresh
            // succeeds without them.
            NetworksSubTab::Networks => false,
            NetworksSubTab::Dns => self.failed_reads.dns_policies && self.dns.total() > 0,
            NetworksSubTab::Vpn => self.vpn.is_stale(),
            NetworksSubTab::Vouchers => self.failed_reads.vouchers && self.vouchers.total() > 0,
        };
        if stale {
            let refresh = KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL);
            toolbar::chip(Some(("^r", refresh)), "last read", "failed".into())
        } else {
            ClickLine::default()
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
                NetworksSubTab::Vpn => "No VPN matches",
                NetworksSubTab::Vouchers => "No voucher matches",
            };
            return format!("{what} \"{}\" (/ then Esc clears the search)", list.query());
        }
        match self.sub_tab {
            NetworksSubTab::Networks => self.networks_empty_reason().to_owned(),
            NetworksSubTab::Dns => self.dns_empty_reason().to_owned(),
            NetworksSubTab::Vpn => self.vpn_empty_reason(),
            NetworksSubTab::Vouchers => self.vouchers_empty_reason().to_owned(),
        }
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
            NetworksSubTab::Vpn => self.vpn_hints(),
            NetworksSubTab::Vouchers => self.voucher_hints(),
        });
        if list.detail_open() {
            hints.push((0, Hint::button("Esc", "close", KeyCode::Esc)));
        }
        hints
    }
}
