//! The Health panel: one line per part of the network, each with its state
//! and what it carries, then the site's totals.

use std::fmt::Write as _;
use std::sync::Arc;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use unifly_api::{Client, ClientType, DeviceState, DeviceType};

use crate::tui::screens::events::render::clip;
use crate::tui::theme;
use crate::tui::widgets::bytes_fmt;

use super::super::DashboardScreen;
use super::super::focus::Panel;
use super::super::subsystems::{HealthState, Subsystem, counted};
use super::{field_label, muted_line};

/// Lines the fullest panel writes: the subsystems, devices, clients,
/// alarms, and firmware.
pub(super) const LINES: u16 = 8;
/// Columns a line's label takes: a margin, the longest label, and a gap.
const LABEL_COLUMN: usize = 1 + "Internet".len() + 1;

fn state_look(state: HealthState) -> (&'static str, Color) {
    match state {
        HealthState::Ok => ("ok", theme::success()),
        HealthState::Warning => ("warning", theme::warning()),
        HealthState::Error => ("error", theme::error()),
        HealthState::Unknown => ("unknown", theme::text_muted()),
    }
}

impl DashboardScreen {
    /// What a healthy subsystem is carrying.
    fn load_text(&self, subsystem: Subsystem) -> Option<String> {
        let equipment = |report: &str, kind: DeviceType, one: &str, many: &str| {
            let health = self.report(report)?;
            // Health counts adopted devices; without it the device list does.
            let count = health
                .num_adopted
                .and_then(|count| usize::try_from(count).ok())
                .unwrap_or_else(|| self.count_devices(kind));
            let clients = health
                .num_sta
                .and_then(|count| usize::try_from(count).ok())
                .map(|count| counted(count, "client", "clients"));
            let equipment = counted(count, one, many);
            Some(match clients {
                Some(clients) => format!("{equipment}, {clients}"),
                None => equipment,
            })
        };
        match subsystem {
            Subsystem::Internet => self
                .report("www")
                .and_then(|www| www.latency)
                .map(|latency| format!("{latency:.0} ms latency")),
            Subsystem::Wifi => equipment("wlan", DeviceType::AccessPoint, "AP", "APs"),
            Subsystem::Lan => equipment("lan", DeviceType::Switch, "switch", "switches"),
            Subsystem::Vpn => {
                let extra = &self.report("vpn")?.extra;
                let active = extra
                    .get("remote_user_num_active")
                    .and_then(serde_json::Value::as_u64)
                    .and_then(|count| usize::try_from(count).ok())?;
                Some(counted(active, "remote user", "remote users"))
            }
        }
    }

    /// The traffic a subsystem reports, both directions together. A report
    /// without one is unknown, not idle.
    fn rate_text(&self, subsystem: Subsystem) -> Option<String> {
        let health = self.report(match subsystem {
            Subsystem::Internet => "wan",
            Subsystem::Wifi => "wlan",
            Subsystem::Lan => "lan",
            Subsystem::Vpn => return None,
        })?;
        if health.tx_bytes_r.is_none() && health.rx_bytes_r.is_none() {
            return None;
        }
        let total = health
            .tx_bytes_r
            .unwrap_or(0)
            .saturating_add(health.rx_bytes_r.unwrap_or(0));
        Some(bytes_fmt::fmt_rate(total))
    }

    fn count_devices(&self, kind: DeviceType) -> usize {
        self.devices
            .iter()
            .filter(|device| device.device_type == kind)
            .count()
    }

    /// A subsystem's line: its state's dot, then why it is in trouble or
    /// what it carries, then its traffic against the right edge where there
    /// is room. The state is spelled out when there is nothing else to say.
    fn subsystem_line(&self, subsystem: Subsystem, width: usize) -> Line<'static> {
        let state = self.health_state(subsystem);
        let (word, color) = state_look(state);
        let (text, text_color) = if let Some(reason) = self.health_reason(subsystem) {
            (reason, color)
        } else if state == HealthState::Ok
            && let Some(load) = self.load_text(subsystem)
        {
            (load, theme::text_secondary())
        } else {
            (word.to_owned(), color)
        };
        let room = width.saturating_sub(LABEL_COLUMN + 2 + 1);
        let text = clip(&text, room);
        let used = Span::raw(text.as_str()).width();
        let mut spans = vec![
            field_label(subsystem.label(), LABEL_COLUMN),
            Span::styled("● ", Style::default().fg(color)),
            Span::styled(text, Style::default().fg(text_color)),
        ];
        let rate = self.rate_text(subsystem).unwrap_or_default();
        if used + 2 + rate.len() <= room {
            spans.push(Span::styled(
                format!("{rate:>pad$}", pad = room - used),
                Style::default().fg(theme::text_muted()),
            ));
        }
        Line::from(spans)
    }

    /// A line of site totals, in the fullest wording that fits.
    fn total_line(
        label: &str,
        wordings: &[String],
        color: Color,
        width: usize,
    ) -> Option<Line<'static>> {
        let room = width.saturating_sub(LABEL_COLUMN + 1);
        let text = wordings
            .iter()
            .find(|text| Span::raw(text.as_str()).width() <= room)
            .or(wordings.last())?;
        Some(Line::from(vec![
            field_label(label, LABEL_COLUMN),
            Span::styled(clip(text, room), Style::default().fg(color)),
        ]))
    }

    fn totals(&self, width: usize) -> Vec<Line<'static>> {
        let quiet = theme::text_secondary();
        let clients = self.clients.len();
        let count = |kinds: &[ClientType]| {
            let of_kind = |client: &&Arc<Client>| kinds.contains(&client.client_type);
            self.clients.iter().filter(of_kind).count()
        };
        let wireless = count(&[ClientType::Wireless]);
        let wired = count(&[ClientType::Wired]);
        let vpn = count(&[ClientType::Vpn, ClientType::Teleport]);
        // What is left over is named too, so the parts add up to the total.
        let mut parts = format!("{clients} total, {wireless} WiFi, {wired} wired");
        for (count, label) in [(vpn, "VPN"), (clients - wireless - wired - vpn, "other")] {
            if count > 0 {
                let _ = write!(parts, ", {count} {label}");
            }
        }
        let devices = self.devices.len();
        let online = self
            .devices
            .iter()
            .filter(|device| device.state == DeviceState::Online)
            .count();
        let outdated = self
            .devices
            .iter()
            .filter(|device| device.firmware_updatable)
            .count();

        let mut lines = Vec::new();
        if self.devices_loaded {
            lines.extend(Self::total_line(
                "Devices",
                &[format!("{online} of {devices} online")],
                if online == devices {
                    quiet
                } else {
                    theme::text_primary()
                },
                width,
            ));
            lines.extend(Self::total_line(
                "Clients",
                &if clients == 0 {
                    vec!["none connected".to_owned()]
                } else {
                    vec![
                        parts,
                        format!("{clients} ({wireless} WiFi)"),
                        clients.to_string(),
                    ]
                },
                quiet,
                width,
            ));
        }
        if let Some(alarms) = &self.alarms.active {
            let (text, color) = match alarms.len() {
                0 => ("none active".to_owned(), quiet),
                count => (format!("{count} active"), theme::text_primary()),
            };
            lines.extend(Self::total_line("Alarms", &[text], color, width));
        }
        if self.devices_loaded {
            let text = match outdated {
                0 => "no updates reported".to_owned(),
                count => format!("{} ready", counted(count, "update", "updates")),
            };
            lines.extend(Self::total_line("Firmware", &[text], quiet, width));
        }
        lines
    }

    pub(super) fn render_health(&self, frame: &mut Frame, area: Rect) {
        let block = self.panel_block(Panel::Health, "Health");
        let width = usize::from(block.inner(area).width);
        let mut lines: Vec<Line> = if self.health.reports.is_empty() {
            let why = if self.access.is_some_and(|access| !access.session) {
                "Site health needs a controller session"
            } else {
                self.empty_text("No health reported yet")
            };
            vec![muted_line(why)]
        } else {
            Subsystem::ALL
                .into_iter()
                .map(|subsystem| self.subsystem_line(subsystem, width))
                .collect()
        };
        lines.extend(self.totals(width));
        frame.render_widget(Paragraph::new(lines).block(block), area);
    }
}
