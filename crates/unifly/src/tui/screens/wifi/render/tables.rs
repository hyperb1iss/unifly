//! The WiFi screen's tables: AP health, wireless clients, SSIDs, neighbor
//! APs, and roam history, each sized to what its cells hold and drawn
//! straight into the screen's frame. A table with no rows draws one line
//! saying why instead of a bare header.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use unifly_api::model::Bandwidth;
use unifly_api::{Device, DeviceState};

use super::panels::{bands_label, busy_color, enabled_label, security_label};
use super::{health_color, render_notice, state_color, state_label};
use crate::cli::event_name::ConnectionChange;
use crate::tui::action::{WifiBand, WifiSortField};
use crate::tui::screens::wifi::WifiScreen;
use crate::tui::screens::wifi::ssid_detail::Setting;
use crate::tui::screens::wifi::state::{
    band_from_frequency, display_client_name, display_device_name, neighbor_name,
};
use crate::tui::table::{Sheet, known, marker};
use crate::tui::theme;
use crate::tui::widgets::bytes_fmt::{fmt_bits_short, fmt_uptime};
use crate::tui::widgets::signal_bars::signal_reading;
use crate::tui::widgets::status_indicator::change_mark;

/// Panel width below which the AP table folds its three band columns into
/// one compact Channels column.
const AP_BANDS_TABLE: u16 = 70;

/// A header with an arrow on the column the table is sorted by: down for
/// largest first, up for smallest first.
fn sorted_header(label: &str, sort: WifiSortField, field: WifiSortField) -> String {
    if sort != field {
        return label.to_owned();
    }
    let descending = matches!(
        field,
        WifiSortField::Health | WifiSortField::Clients | WifiSortField::Signal
    );
    format!(
        "{label} {}",
        if descending { '\u{25BE}' } else { '\u{25B4}' }
    )
}

/// A count, or a dash when the controller cannot report it.
pub(super) fn count_label(count: Option<usize>) -> String {
    count.map_or_else(|| "─".to_owned(), |count| count.to_string())
}

/// How long ago a neighbor was last heard, from its age in seconds.
fn age_label(secs: i64) -> String {
    match secs {
        ..60 => format!("{}s", secs.max(0)),
        60..3600 => format!("{}m", secs / 60),
        _ => format!("{}h", secs / 3600),
    }
}

impl WifiScreen {
    /// The Health cell of `ap`. An AP that is not online shows what it is
    /// doing instead of a score it cannot have.
    fn ap_health_cell(&self, ap: &Device) -> Line<'static> {
        if ap.state == DeviceState::Online {
            health_cell(self.ap_health(ap))
        } else {
            Line::styled(
                state_label(ap.state),
                Style::default().fg(state_color(ap.state)),
            )
        }
    }

    pub(super) fn render_ap_table(&self, frame: &mut Frame, inner: Rect) {
        let aps = self.ap_devices();
        if aps.is_empty() {
            render_notice(frame, inner, &self.ap_empty_reason());
            return;
        }

        let selected = self.ap_table_state.selected().unwrap_or(0);
        let sort = self.ap_sort;
        let focus = self.focused_ap.as_ref().map(|focused| &focused.id);
        let len = aps.len();
        let bands: Vec<[Vec<String>; 3]> = aps
            .iter()
            .map(|ap| radio_channels(ap, self.ap_channel_profile(ap)))
            .collect();

        let mut sheet = Sheet::new(len, Some(selected));
        sheet
            .column(sorted_header(" AP", sort, WifiSortField::Name), |row| {
                let style = if focus == Some(&aps[row].id) {
                    Style::default()
                        .fg(theme::accent_tertiary())
                        .add_modifier(Modifier::BOLD)
                } else {
                    theme::row_name(row == selected)
                };
                marked(row == selected, display_device_name(aps[row]), style)
            })
            .max(33)
            .shrink_to(10);
        sheet
            .column("Model", |row| known(aps[row].model.clone()))
            .max(24)
            .rank(3);
        sheet
            .column(
                sorted_header("Clients", sort, WifiSortField::Clients),
                |row| known(self.ap_client_count(aps[row]).map(|n| n.to_string())),
            )
            .number();
        sheet
            .column(
                sorted_header("Health", sort, WifiSortField::Health),
                |row| self.ap_health_cell(aps[row]),
            )
            .number();
        sheet
            .column("Signal", |row| {
                known(self.ap_signal(aps[row]).map(signal_reading))
            })
            .rank(2)
            .number();
        if inner.width < AP_BANDS_TABLE {
            let header = sorted_header("Channels", sort, WifiSortField::Channel);
            sheet
                .column(header, |row| known(compact_channels(&bands[row])))
                .max(24)
                .shrink_to(8);
        } else {
            for (slot, band) in WifiBand::ALL.into_iter().enumerate() {
                // The channel sort orders by each AP's lowest channel,
                // which is its 2.4 GHz radio.
                let header = if slot == 0 {
                    sorted_header(band.label(), sort, WifiSortField::Channel)
                } else {
                    band.label().to_owned()
                };
                let (aps, bands) = (&aps, &bands);
                sheet
                    .column(header, move |row| known(band_cell(&bands[row][slot])))
                    .max(32)
                    .shrink_to(7);
                sheet
                    .column("Busy", move |row| {
                        let busy = band_busy(aps[row], band);
                        known(busy.map(|pct| {
                            let color = busy_color(pct);
                            let style =
                                color.map_or_else(Style::default, |c| Style::default().fg(c));
                            Line::styled(format!("{pct:.0}%"), style)
                        }))
                    })
                    .rank(1)
                    .number();
            }
        }
        sheet
            .column("Uptime", |row| {
                known(aps[row].stats.uptime_secs.map(fmt_uptime))
            })
            .rank(4)
            .number();

        let table = sheet.lay_out(inner.width).into_table();
        let state = self
            .ap_scroll
            .render(frame, table, inner, &self.ap_table_state, len);
        self.hits.borrow_mut().push_table_rows(inner, &state, len);
    }

    pub(super) fn render_client_table(&self, frame: &mut Frame, inner: Rect) {
        let clients = self.wireless_clients();
        if clients.is_empty() {
            render_notice(frame, inner, &self.client_empty_reason());
            return;
        }

        let selected = self.client_table_state.selected().unwrap_or(0);
        let sort = self.client_sort;
        let len = clients.len();
        let wireless = |row: usize| clients[row].wireless.as_ref();

        let mut sheet = Sheet::new(len, Some(selected));
        sheet
            .column(sorted_header(" Client", sort, WifiSortField::Name), |row| {
                let client = clients[row];
                let name = display_client_name(client);
                if client.blocked {
                    let style = Style::default().fg(theme::error());
                    marked(row == selected, format!("{name} (blocked)"), style)
                } else {
                    marked(row == selected, name, theme::row_name(row == selected))
                }
            })
            .max(33)
            .shrink_to(10);
        sheet
            .column("AP", |row| self.client_ap_name(clients[row]))
            .max(24)
            .rank(1);
        sheet
            .column("SSID", |row| {
                known(wireless(row).and_then(|wireless| wireless.ssid.clone()))
            })
            .max(20)
            .rank(3);
        sheet
            .column("Radio", |row| {
                known(wireless(row).and_then(|wireless| {
                    let band = wireless
                        .frequency_ghz
                        .map(|frequency| band_from_frequency(frequency).label().to_owned());
                    let channel = wireless.channel.map(|channel| format!("ch {channel}"));
                    let parts: Vec<String> = band.into_iter().chain(channel).collect();
                    (!parts.is_empty()).then(|| parts.join(" \u{00B7} "))
                }))
            })
            .rank(4);
        sheet
            .column(
                sorted_header("Signal", sort, WifiSortField::Signal),
                |row| {
                    let signal = wireless(row).and_then(|wireless| wireless.signal_dbm);
                    known(signal.map(signal_reading))
                },
            )
            .at_least(8)
            .number();
        sheet
            .column(
                sorted_header("Health", sort, WifiSortField::Health),
                |row| health_cell(wireless(row).and_then(|wireless| wireless.satisfaction)),
            )
            .number();
        let mbps = |kbps: Option<u64>| known(kbps.map(|kbps| ((kbps + 500) / 1000).to_string()));
        sheet
            .column("TX Mbps", move |row| {
                mbps(wireless(row).and_then(|wireless| wireless.tx_rate_kbps))
            })
            .rank(2)
            .number();
        sheet
            .column("RX Mbps", move |row| {
                mbps(wireless(row).and_then(|wireless| wireless.rx_rate_kbps))
            })
            .rank(2)
            .number();

        let table = sheet.lay_out(inner.width).into_table();
        let state = self
            .client_scroll
            .render(frame, table, inner, &self.client_table_state, len);
        self.hits.borrow_mut().push_table_rows(inner, &state, len);
    }

    pub(super) fn render_ssid_table(&self, frame: &mut Frame, inner: Rect) {
        let ssids = self.visible_ssids();
        if ssids.is_empty() {
            render_notice(frame, inner, &self.ssid_empty_reason());
            return;
        }

        let selected = self.ssid_table_state.selected().unwrap_or(0);
        let len = ssids.len();
        // An SSID that is switched off steps back as a whole.
        let quiet = |row: usize| {
            if ssids[row].enabled {
                Style::default()
            } else {
                Style::default().fg(theme::text_muted())
            }
        };

        let mut sheet = Sheet::new(len, Some(selected));
        sheet
            .column(" SSID", |row| {
                let style = if ssids[row].enabled {
                    theme::row_name(row == selected)
                } else {
                    quiet(row)
                };
                marked(row == selected, ssids[row].name.clone(), style)
            })
            .max(33)
            .shrink_to(10);
        sheet.column("State", |row| {
            let color = if ssids[row].enabled {
                theme::success()
            } else {
                theme::text_muted()
            };
            Line::styled(enabled_label(ssids[row]), Style::default().fg(color))
        });
        sheet
            .column("Clients", |row| {
                let count = self.ssid_client_count(&ssids[row].name);
                known(count.map(|count| Line::styled(count.to_string(), quiet(row))))
            })
            .number();
        sheet
            .column("Health", |row| {
                health_cell(self.stations.on_ssid(&ssids[row].name).health)
            })
            .rank(3)
            .number();
        let rate = |row: usize, side: fn(Bandwidth) -> u64| {
            let now = self.stations.on_ssid(&ssids[row].name).bandwidth;
            known(now.map(|now| fmt_bits_short(side(now))))
        };
        sheet
            .column("TX bps", move |row| rate(row, |now| now.tx_bytes_per_sec))
            .rank(4)
            .number();
        sheet
            .column("RX bps", move |row| rate(row, |now| now.rx_bytes_per_sec))
            .rank(4)
            .number();
        sheet
            .column("Security", |row| {
                Line::styled(security_label(ssids[row].security), quiet(row))
            })
            .shrink_to(8);
        sheet.column("Bands", |row| {
            Line::styled(bands_label(ssids[row]), quiet(row))
        });
        sheet
            .column("Network", |row| {
                let id = ssids[row].network_id.as_ref();
                let name = id.and_then(|id| self.network_names.get(id).cloned());
                known(name.map(|name| Line::styled(name, quiet(row))))
            })
            .max(24)
            .rank(1);
        sheet
            .column("Hidden", |row| {
                let hidden = self.ssid_setting(ssids[row], |ssid| ssid.hidden);
                known(match hidden {
                    Setting::On => Some("hidden"),
                    Setting::Off | Setting::Absent => None,
                    Setting::Reading => Some("\u{2026}"),
                    Setting::Unknown => Some("?"),
                })
            })
            .rank(2);

        let table = sheet.lay_out(inner.width).into_table();
        let state = self
            .ssid_scroll
            .render(frame, table, inner, &self.ssid_table_state, len);
        self.hits.borrow_mut().push_table_rows(inner, &state, len);
    }

    pub(super) fn render_neighbors(&self, frame: &mut Frame, inner: Rect) {
        // Without a session the scan cannot be this controller's.
        let neighbors = self.visible_neighbors();
        if neighbors.is_empty() || self.session_missing() {
            render_notice(frame, inner, &self.neighbor_empty_reason());
            return;
        }

        let selected = self.neighbor_table_state.selected().unwrap_or(0);
        let sort = self.neighbor_sort;
        let len = neighbors.len();

        let mut sheet = Sheet::new(len, Some(selected));
        sheet
            .column(sorted_header(" SSID", sort, WifiSortField::Name), |row| {
                let neighbor = neighbors[row];
                let name = neighbor_name(neighbor);
                let style = if neighbor.is_rogue {
                    Style::default().fg(theme::warning())
                } else if name.is_none() {
                    Style::default().fg(theme::text_muted())
                } else {
                    theme::row_name(row == selected)
                };
                // Ahead of the name, where a narrow column cannot cut it.
                let rogue = if neighbor.is_rogue { "[rogue] " } else { "" };
                let name = format!("{rogue}{}", name.unwrap_or("(hidden)"));
                marked(row == selected, name, style)
            })
            .max(33)
            .shrink_to(10);
        sheet
            .column(sorted_header("Ch", sort, WifiSortField::Channel), |row| {
                known(neighbors[row].channel.map(|channel| channel.to_string()))
            })
            .number();
        sheet
            .column(
                sorted_header("Signal", sort, WifiSortField::Signal),
                |row| {
                    let signal = neighbors[row].signal.or(neighbors[row].rssi);
                    known(signal.map(signal_reading))
                },
            )
            .number();
        sheet
            .column(
                sorted_header("Security", sort, WifiSortField::Security),
                |row| {
                    known(neighbors[row].security.clone().map(|mode| {
                        // The scan shouts it; the SSIDs tab says it.
                        if mode == "OPEN" {
                            "Open".to_owned()
                        } else {
                            mode
                        }
                    }))
                },
            )
            .max(24)
            .shrink_to(8);
        sheet
            .column("Heard by", |row| self.neighbor_observer(neighbors[row]))
            .max(20)
            .shrink_to(8);
        sheet
            .column("Age", |row| known(neighbors[row].age.map(age_label)))
            .number();
        // The widest and least read, so only where there is room.
        sheet
            .column("BSSID", |row| neighbors[row].bssid.clone())
            .rank(1);

        let table = sheet.lay_out(inner.width).into_table();
        let state =
            self.neighbor_scroll
                .render(frame, table, inner, &self.neighbor_table_state, len);
        self.hits.borrow_mut().push_table_rows(inner, &state, len);
    }

    pub(super) fn render_roaming(&self, frame: &mut Frame, inner: Rect) {
        if let Some(reason) = self.roam_empty_reason() {
            render_notice(frame, inner, &reason);
            return;
        }
        let roams = &self.roam_rows;
        let selected = self.roam_table_state.selected().unwrap_or(0);
        let len = roams.len();

        let mut sheet = Sheet::new(len, Some(selected));
        sheet.column(" Time", |row| {
            marked(row == selected, roams[row].time.clone(), Style::default())
        });
        sheet
            .column("Event", |row| {
                let event = Span::raw(roams[row].event.clone());
                // A roam is the ordinary row here, so it stays quiet.
                match roams[row].change {
                    None | Some(ConnectionChange::Roamed) => event,
                    Some(change) => event.style(Style::default().fg(change_mark(change).1)),
                }
            })
            .max(24)
            .shrink_to(8);
        sheet
            .column("From", |row| roams[row].from_ap.clone())
            .max(24)
            .shrink_to(8);
        sheet
            .column("To", |row| roams[row].to_ap.clone())
            .max(24)
            .shrink_to(8);
        sheet
            .column("Signal", |row| known(roams[row].signal.map(signal_reading)))
            .number();
        sheet.column("Radio", |row| roams[row].radio.clone());

        let table = sheet.lay_out(inner.width).into_table();
        let state = self
            .roam_scroll
            .render(frame, table, inner, &self.roam_table_state, len);
        self.hits.borrow_mut().push_table_rows(inner, &state, len);
    }
}

/// The first cell of a row: the cursor, then `name`.
fn marked(is_selected: bool, name: String, style: Style) -> Line<'static> {
    Line::from(vec![marker(is_selected), Span::styled(name, style)])
}

/// A WiFi experience score in the color that says how good it is.
fn health_cell(health: Option<u8>) -> Line<'static> {
    let style = Style::default().fg(health_color(health));
    known(health.map(|score| Line::styled(format!("{score}%"), style)))
}

/// Each band's channels on `ap`, slotted as [2.4 GHz, 5 GHz, 6 GHz], as
/// "channel · width" labels from its radio table. An AP without radio data
/// falls back to `profile`, the channel its clients report.
fn radio_channels(ap: &Device, profile: Option<(u32, WifiBand)>) -> [Vec<String>; 3] {
    let mut bands: [Vec<String>; 3] = Default::default();
    for radio in &ap.radios {
        let Some(channel) = radio.channel else {
            continue;
        };
        let label = radio.channel_width_mhz.map_or_else(
            || channel.to_string(),
            |width| format!("{channel} · {width} MHz"),
        );
        bands[band_slot(band_from_frequency(radio.frequency_ghz))].push(label);
    }
    if bands.iter().all(Vec::is_empty)
        && let Some((channel, band)) = profile
    {
        bands[band_slot(band)].push(channel.to_string());
    }
    bands
}

/// How much of the air `ap` hears in `band` is in use, in percent. An AP
/// with two radios in a band answers for the busier one.
fn band_busy(ap: &Device, band: WifiBand) -> Option<f64> {
    ap.radios
        .iter()
        .filter(|radio| band_from_frequency(radio.frequency_ghz) == band)
        .filter_map(|radio| radio.channel_utilization_pct)
        .reduce(f64::max)
}

fn band_slot(band: WifiBand) -> usize {
    match band {
        WifiBand::TwoGhz => 0,
        WifiBand::FiveGhz => 1,
        WifiBand::SixGhz => 2,
    }
}

/// One band column's cell: its channels, if the AP has a radio there.
fn band_cell(labels: &[String]) -> Option<String> {
    (!labels.is_empty()).then(|| labels.join(", "))
}

/// Every radio's channel number on one line ("1/100/133"), for the compact
/// AP table.
fn compact_channels(bands: &[Vec<String>; 3]) -> Option<String> {
    let channels: Vec<&str> = bands
        .iter()
        .flatten()
        .map(|label| label.split(' ').next().unwrap_or(label))
        .collect();
    (!channels.is_empty()).then(|| channels.join("/"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use unifly_api::Device;

    use std::sync::Arc;

    use super::{compact_channels, radio_channels};
    use crate::tui::action::{Action, WifiBand};
    use crate::tui::screens::wifi::WifiScreen;
    use crate::tui::table::render_lines;

    fn ap(radios: &serde_json::Value) -> Device {
        serde_json::from_value(json!({
            "id": "ap", "mac": "aa:bb:cc:dd:ee:01", "ip": null, "wan_ipv6": null,
            "name": "ap-atrium", "model": "U7 Pro", "device_type": "AccessPoint",
            "state": "Online", "firmware_version": null, "firmware_updatable": false,
            "adopted_at": null, "provisioned_at": null, "last_seen": null, "serial": null,
            "supported": true, "ports": [], "radios": radios, "uplink_device_id": null,
            "uplink_device_mac": null, "has_switching": false, "has_access_point": true,
            "stats": {}, "client_count": null, "origin": null
        }))
        .expect("access point fixture should deserialize")
    }

    fn radio(frequency_ghz: f32, channel: u32, width: u32) -> serde_json::Value {
        json!({
            "frequency_ghz": frequency_ghz, "channel": channel, "channel_width_mhz": width,
            "wlan_standard": "802.11be", "tx_retries_pct": null,
            "channel_utilization_pct": null
        })
    }

    #[test]
    fn a_tap_inside_the_panel_under_the_table_changes_nothing() {
        use crate::tui::component::Component;
        use crate::tui::widgets::click::left_click;

        let named = |id: &str, name: &str| {
            let mut device = ap(&json!([radio(5.0, 36, 80)]));
            device.id = unifly_api::EntityId::Legacy(id.into());
            device.name = Some(name.into());
            Arc::new(device)
        };
        let mut screen = WifiScreen::new();
        screen.apply_action(&Action::DevicesUpdated(Arc::new(
            (0..8)
                .map(|index| named(&format!("ap-{index}"), &format!("ap-{index}")))
                .collect(),
        )));
        screen.overview_panel = crate::tui::screens::wifi::OverviewPanel::Detail;
        let selected = screen.ap_table_state.selected();

        // Under 110 columns the AP detail sits under the table.
        let rows = render_lines(80, 22, |frame, area| screen.render(frame, area));
        let panel = rows
            .iter()
            .position(|row| row.contains("AP Detail"))
            .expect("the panel is drawn");
        let inside = u16::try_from(panel + 2).expect("a row on screen");
        let action = screen.handle_mouse_input(left_click(40, inside));

        assert!(action.is_none(), "{action:?}");
        assert_eq!(screen.ap_table_state.selected(), selected);
        assert_eq!(
            screen.overview_panel,
            crate::tui::screens::wifi::OverviewPanel::Detail
        );
    }

    #[test]
    fn every_radio_lands_in_its_band() {
        let tri_band = ap(&json!([
            radio(2.4, 6, 20),
            radio(5.0, 116, 40),
            radio(6.0, 165, 160)
        ]));
        let bands = radio_channels(&tri_band, None);
        assert_eq!(
            bands,
            [
                vec!["6 · 20 MHz".to_owned()],
                vec!["116 · 40 MHz".to_owned()],
                vec!["165 · 160 MHz".to_owned()],
            ]
        );
        assert_eq!(compact_channels(&bands).as_deref(), Some("6/116/165"));
    }

    #[test]
    fn dual_band_aps_leave_six_ghz_empty() {
        let dual_band = ap(&json!([radio(2.4, 11, 20), radio(5.0, 36, 80)]));
        let bands = radio_channels(&dual_band, Some((11, WifiBand::TwoGhz)));
        assert_eq!(bands[2], Vec::<String>::new());
        assert_eq!(bands[1], vec!["36 · 80 MHz".to_owned()]);
    }

    #[test]
    fn ap_table_lists_every_band_of_a_tri_band_ap() {
        let tri_band = ap(&json!([
            radio(2.4, 6, 20),
            radio(5.0, 116, 40),
            radio(6.0, 165, 160)
        ]));
        let mut screen = WifiScreen::new();
        screen.apply_action(&Action::DevicesUpdated(Arc::new(vec![Arc::new(tri_band)])));

        let text =
            render_lines(120, 8, |frame, area| screen.render_ap_table(frame, area)).join("\n");
        for expected in [
            "2.4 GHz",
            "5 GHz",
            "6 GHz",
            "6 · 20 MHz",
            "116 · 40 MHz",
            "165 · 160 MHz",
        ] {
            assert!(text.contains(expected), "missing {expected:?}:\n{text}");
        }
    }

    #[test]
    fn a_wide_ap_table_says_how_busy_each_radio_is() {
        let mut busy = radio(2.4, 6, 20);
        busy["channel_utilization_pct"] = json!(51.4);
        let two_band = ap(&json!([busy, radio(5.0, 116, 40)]));
        let mut screen = WifiScreen::new();
        screen.apply_action(&Action::DevicesUpdated(Arc::new(vec![Arc::new(two_band)])));
        let draw =
            |width| render_lines(width, 3, |frame, area| screen.render_ap_table(frame, area));

        let rows = draw(140);
        assert_eq!(rows[0].matches("Busy").count(), 3, "{rows:#?}");
        assert!(rows[1].contains("51%"), "{rows:#?}");
        assert!(
            !rows[1].contains(" 0%"),
            "an unknown load is not zero: {rows:#?}"
        );
        assert!(!draw(80)[0].contains("Busy"));
    }

    #[test]
    fn aps_without_radio_data_fall_back_to_the_client_channel() {
        let bare = ap(&json!([]));
        let bands = radio_channels(&bare, Some((36, WifiBand::FiveGhz)));
        assert_eq!(bands, [vec![], vec!["36".to_owned()], vec![]]);
        assert_eq!(compact_channels(&radio_channels(&bare, None)), None);
    }
}
