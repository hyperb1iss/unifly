//! Dashboard panel rendering split into focused submodules.
//!
//! Each panel keeps its own rendering logic so the main screen shell stays
//! small and the layout remains easy to navigate.

mod attention;
mod gateway;
mod health;
mod networks;
mod recent_events;
mod top_clients;
mod traffic_chart;
mod wifi_aps;

use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};

use unifly_api::DeviceType;

use crate::tui::theme;

use super::DashboardScreen;
use super::focus::Panel;
use super::layout::{self, Content};

impl DashboardScreen {
    pub(super) fn render_dashboard(&self, frame: &mut ratatui::Frame, area: Rect) {
        self.hits.borrow_mut().clear();
        self.placed.borrow_mut().clear();
        self.age_drawn.replace(self.refresh_age_str());

        if area.width < 40 || area.height < 12 {
            let mut lines: Vec<Line> = self
                .attention
                .concerns
                .iter()
                .take(usize::from(area.height.saturating_sub(1)))
                .map(|concern| Line::from(concern.text.clone()))
                .collect();
            lines.push(Line::from(format!(
                "Devices: {} │ Clients: {}",
                self.devices.len(),
                self.clients.len()
            )));
            frame.render_widget(Paragraph::new(lines).style(theme::table_row()), area);
            return;
        }

        let placed = layout::place(area, &self.content(area.width));
        self.placed.borrow_mut().clone_from(&placed);
        for (panel, area) in placed {
            match panel {
                Panel::Traffic => self.render_traffic_chart(frame, area),
                Panel::Attention => self.render_attention(frame, area),
                Panel::Gateway => self.render_gateway(frame, area),
                Panel::Health => self.render_health(frame, area),
                Panel::Networks => self.render_networks(frame, area),
                Panel::Wifi => self.render_wifi_aps(frame, area),
                Panel::TopClients => self.render_top_clients(frame, area),
                Panel::Events if area.height < 3 => self.render_latest_event(frame, area),
                Panel::Events => self.render_recent_events(frame, area),
            }
        }
    }

    /// How many lines each panel has to show, for the layout to share the
    /// rows by. Lists count their header.
    fn content(&self, width: u16) -> Content {
        let rows = |count: usize| u16::try_from(count).unwrap_or(u16::MAX / 4);
        let aps = self
            .devices
            .iter()
            .filter(|device| device.device_type == DeviceType::AccessPoint)
            .count();
        Content {
            attention: rows(self.attention_lines(usize::from(layout::attention_width(width)))),
            status: health::LINES,
            networks: rows(self.networks.len() + 1),
            access_points: rows(aps + 1),
            clients: rows(self.clients.len()),
        }
    }

    /// Whether `panel` holds keyboard focus on a focused dashboard.
    pub(super) fn has_focus(&self, panel: Panel) -> bool {
        self.focused && self.focused_panel() == panel
    }

    /// A panel's title: its name, marked when the panel holds focus.
    pub(super) fn panel_title(&self, panel: Panel, name: &str) -> Span<'static> {
        let marker = if self.has_focus(panel) {
            "\u{25B8} "
        } else {
            ""
        };
        Span::styled(format!(" {marker}{name} "), theme::title_style())
    }

    /// A panel's frame, with the focus ring when it holds focus.
    pub(super) fn panel_block(&self, panel: Panel, name: &str) -> Block<'static> {
        self.panel_frame(panel, Line::from(self.panel_title(panel, name)))
    }

    /// The same around a title of more than the panel's name.
    pub(super) fn panel_frame(&self, panel: Panel, title: Line<'static>) -> Block<'static> {
        Block::default()
            .title(title)
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(if self.has_focus(panel) {
                theme::border_focused()
            } else {
                theme::border_default()
            })
    }

    /// What an empty panel says: that the controller is not there yet, or
    /// `nothing` once it is.
    pub(super) fn empty_text(&self, nothing: &'static str) -> &'static str {
        self.link.waiting().unwrap_or(nothing)
    }
}

/// `block` with how many rows its list has no room for on the bottom
/// border, when there are any, and a `note` on them.
pub(super) fn counting_rest(block: Block<'static>, hidden: usize, note: &str) -> Block<'static> {
    if hidden == 0 {
        return block;
    }
    let text = Span::styled(
        format!(" +{hidden} more{note} "),
        Style::default().fg(theme::text_secondary()),
    );
    block.title_bottom(Line::from(text).right_aligned())
}

/// A line's label, `column` columns with its margin and gap.
pub(super) fn field_label(label: &str, column: usize) -> Span<'static> {
    Span::styled(
        format!(" {label:<width$}", width = column.saturating_sub(1)),
        Style::default().fg(theme::text_muted()),
    )
}

/// One muted line for a panel with nothing to list.
pub(super) fn muted_line(text: &str) -> Line<'static> {
    Line::from(Span::styled(
        format!(" {text}"),
        Style::default().fg(theme::text_muted()),
    ))
}

#[cfg(test)]
mod tests {
    use crate::tui::action::Action;
    use crate::tui::component::Component;
    use crate::tui::screen::ScreenId;
    use crate::tui::screens::dashboard::DashboardScreen;
    use crate::tui::table::render_lines;
    use crate::tui::widgets::click::click_label;

    #[test]
    fn the_default_demo_sanitizer_hides_every_address_the_gateway_panel_draws() {
        use crate::config::DemoConfig;
        use crate::sanitizer::Sanitizer;

        let health: unifly_api::HealthSummary = serde_json::from_value(serde_json::json!({
            "subsystem": "wan", "status": "ok", "num_adopted": 1, "num_sta": null,
            "tx_bytes_r": 0, "rx_bytes_r": 0, "latency": 9.0,
            "wan_ip": "73.45.67.89", "gateways": ["73.45.67.1"],
            "extra": {
                "subsystem": "wan", "wan_ip": "73.45.67.89",
                "gateways": ["73.45.67.1"], "wan_ip6": "2601:646:8d00::1",
                "nameservers": ["75.75.75.75", "75.75.76.76"], "isp_name": "Comcast"
            }
        }))
        .expect("health fixture");
        let draw = |config: &DemoConfig| {
            let health = Sanitizer::new(config).sanitize_health_vec(std::slice::from_ref(&health));
            let mut screen = DashboardScreen::new();
            screen
                .update(&Action::HealthUpdated(health))
                .expect("health update");
            render_lines(140, 40, |frame, area| screen.render(frame, area)).join("\n")
        };

        let text = draw(&DemoConfig::default());
        assert!(
            text.contains("\u{2502} Gateway "),
            "the gateway line is drawn:\n{text}"
        );
        for real in ["73.45.67", "2601:646", "75.75.7"] {
            assert!(!text.contains(real), "the panel shows {real}:\n{text}");
        }
        assert!(
            text.contains("Comcast"),
            "ISP names stay unless redact_isp is on"
        );

        let text = draw(&DemoConfig {
            redact_isp: true,
            ..DemoConfig::default()
        });
        assert!(!text.contains("Comcast"), "{text}");
    }

    #[test]
    fn a_panel_tap_opens_its_screen() {
        let mut screen = DashboardScreen::new();
        let rows = render_lines(140, 40, |frame, area| screen.render(frame, area));

        for (title, target) in [
            ("WAN Traffic", ScreenId::Stats),
            ("Top Clients", ScreenId::Clients),
            ("Recent Events", ScreenId::Events),
        ] {
            let action = screen
                .handle_mouse_event(click_label(&rows, title, title))
                .expect("click handling");
            assert!(
                matches!(action, Some(Action::SwitchScreen(screen)) if screen == target),
                "{title}: {action:?}"
            );
        }
    }
}
