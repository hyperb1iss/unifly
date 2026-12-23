use std::sync::Arc;

use super::super::ClientsScreen;
use super::super::labels::LinkIndex;
use super::detail::{detail_height, render_detail};

use crossterm::event::KeyCode;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders};

use unifly_api::{Client, ClientType};

use crate::tui::action::ClientTypeFilter;
use crate::tui::screens::clients::commands::is_authorized;
use crate::tui::screens::clients::state::Fetch;
use crate::tui::screens::clients::view::{FILTER_LABELS, client_name, empty_note};
use crate::tui::screens::devices::grid;
use crate::tui::table::{Sheet, known, marker, place_detail};
use crate::tui::theme;
use crate::tui::widgets::click::{self, Hint};
use crate::tui::widgets::{bytes_fmt, signal_bars, sub_tabs, toolbar};

pub(super) fn render_screen(screen: &ClientsScreen, frame: &mut Frame, area: Rect) {
    screen.hits.borrow_mut().clear();
    let filtered = screen.filtered_clients();

    let block = Block::default()
        .title(title(screen, filtered.len()))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(if screen.focused {
            theme::border_focused()
        } else {
            theme::border_default()
        });

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let [toolbar, body] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(inner);
    render_filter_bar(screen, frame, toolbar);

    if filtered.is_empty() {
        grid::note(frame, body, &empty_state(screen));
        return;
    }
    let Some(client) = screen.detail_client() else {
        render_client_table(screen, frame, body, screen.selected_index());
        return;
    };
    let rows = u16::try_from(filtered.len() + 1).unwrap_or(u16::MAX);
    let place = place_detail(body, rows, |width, room| {
        detail_height(screen, client, width, room)
    });
    let selected = screen
        .detail_client_index()
        .unwrap_or_else(|| screen.selected_index());
    render_client_table(screen, frame, place.list, selected);
    render_detail(screen, frame, place.detail, client);
}

/// What the status bar offers: the commands the selected client can take,
/// behind the way into its detail or out of it.
pub(in crate::tui::screens::clients) fn status_hints(screen: &ClientsScreen) -> Vec<(u8, Hint)> {
    if let Some(client) = screen.detail_client() {
        let mut hints = command_hints(screen, client);
        hints.push((0, Hint::button("Esc", "close", KeyCode::Esc)));
        return hints;
    }
    let Some(client) = screen.selected_client() else {
        return Vec::new();
    };
    let mut hints = vec![(0, Hint::button("Enter", "detail", KeyCode::Enter))];
    hints.extend(command_hints(screen, client));
    hints
}

/// The screen title: how many clients show, of how many, and the search
/// query narrowing them.
fn title(screen: &ClientsScreen, shown: usize) -> Line<'static> {
    let total = screen.clients.len();
    let count = if shown == total {
        format!(" Clients ({total}) ")
    } else {
        format!(" Clients ({shown}/{total}) ")
    };
    let mut spans = vec![Span::styled(count, theme::title_style())];
    if !screen.search_query.is_empty() {
        spans.push(Span::styled(
            format!("[\"{}\"] ", screen.search_query),
            Style::default().fg(theme::warning()),
        ));
    }
    Line::from(spans)
}

/// What the table area says when it has no rows: still waiting for the
/// controller, nobody connected, or nobody passing the filter.
fn empty_state(screen: &ClientsScreen) -> String {
    if screen.access.is_none() && screen.clients.is_empty() {
        return "Waiting for the controller\u{2026}".into();
    }
    if !screen.search_query.is_empty() {
        return format!(
            "No client matches \"{}\" (/ then Esc clears the search)",
            screen.search_query
        );
    }
    if screen.filter == ClientTypeFilter::Blocked {
        match &screen.offline_blocked_status {
            Fetch::Unasked | Fetch::Loading => return "Loading blocked clients\u{2026}".into(),
            Fetch::Unavailable(reason) => {
                return format!("Offline blocked clients are not listed: {reason}");
            }
            Fetch::Loaded => {}
        }
    }
    empty_note(screen.filter).into()
}

/// The type filter strip, with the sort against the right edge.
fn render_filter_bar(screen: &ClientsScreen, frame: &mut Frame, area: Rect) {
    let filters = sub_tabs::sub_tab_strip(&FILTER_LABELS, screen.filter_index());
    // `s` belongs to the table, so the chip is only a button while no
    // detail has the keys.
    let key = (!screen.detail_open).then(|| ("s", click::char_key('s')));
    let sort = toolbar::chip(key, "sort", screen.sort.label());
    toolbar::render(frame, area, filters, sort, &mut screen.hits.borrow_mut());
}

/// Hints for the commands `client` can take in its state and under the
/// controller's access, ranked for a narrow bar. The block hint says
/// which way `b` goes.
pub(super) fn command_hints(screen: &ClientsScreen, client: &Client) -> Vec<(u8, Hint)> {
    if client.hardware_mac().is_none() {
        return Vec::new();
    }
    let block = if client.blocked { "unblock" } else { "block" };
    let mut hints = vec![
        (0, Hint::button("D", "diagnose", click::char_key('D'))),
        (1, Hint::button("b", block, click::char_key('b'))),
    ];
    let session = screen.has_session();
    let connected = !screen.is_offline(client);
    if connected && client.client_type == ClientType::Wireless {
        hints.push((1, Hint::button("x", "kick", click::char_key('x'))));
    }
    if session && connected && client.is_guest {
        let guest = if is_authorized(client) {
            "revoke guest"
        } else {
            "authorize"
        };
        hints.push((2, Hint::button("A", guest, click::char_key('A'))));
    }
    if session && connected && ClientsScreen::can_reserve(client) {
        hints.push((4, Hint::button("I", "fixed IP", click::char_key('I'))));
    }
    if session {
        hints.push((5, Hint::button("F", "forget", click::char_key('F'))));
    }
    hints
}

/// The Clients table: what tells the clients apart, then what each is
/// doing, with more of both where the width allows.
fn render_client_table(screen: &ClientsScreen, frame: &mut Frame, area: Rect, selected: usize) {
    let filtered = &screen.rows;
    let len = filtered.len();
    let selected = selected.min(len.saturating_sub(1));
    let now = jiff::Timestamp::now();

    let mut sheet = Sheet::new(len, Some(selected));
    identity_columns(&mut sheet, screen, filtered, selected);
    sheet
        .column("Link", |row| link_cell(&screen.links, &filtered[row]))
        .at_least(8)
        .number();
    let rate = |bytes_per_sec: u64| Some(bytes_fmt::fmt_bits_short(bytes_per_sec));
    sheet
        .column("TX bps", move |row| {
            known(
                filtered[row]
                    .bandwidth
                    .and_then(|now| rate(now.tx_bytes_per_sec)),
            )
        })
        .rank(4)
        .number();
    sheet
        .column("RX bps", move |row| {
            known(
                filtered[row]
                    .bandwidth
                    .and_then(|now| rate(now.rx_bytes_per_sec)),
            )
        })
        .rank(4)
        .number();
    sheet
        .column("TX total", |row| {
            known(filtered[row].tx_bytes.map(bytes_fmt::fmt_bytes_short))
        })
        .number();
    sheet
        .column("RX total", |row| {
            known(filtered[row].rx_bytes.map(bytes_fmt::fmt_bytes_short))
        })
        .number();
    sheet
        .column("Duration", move |row| {
            known(filtered[row].connected_at.map(|since| {
                let secs = now.duration_since(since).as_secs().max(0);
                bytes_fmt::fmt_uptime(u64::try_from(secs).unwrap_or_default())
            }))
        })
        .number();

    let state = sheet.draw(frame, area, &screen.table_scroll, filtered);
    screen.hits.borrow_mut().push_table_rows(area, &state, len);
}

/// The columns that say which client it is and where it connects.
fn identity_columns<'a>(
    sheet: &mut Sheet<'a>,
    screen: &'a ClientsScreen,
    filtered: &'a [Arc<Client>],
    selected: usize,
) {
    sheet.column(" Type", move |row| {
        type_cell(row == selected, &filtered[row])
    });
    sheet
        .column("Name", move |row| {
            let name = client_name(&filtered[row]).to_owned();
            Line::styled(name, theme::row_name(row == selected))
        })
        .max(32)
        .shrink_to(10);
    sheet
        .column("IP", |row| {
            let address = Style::default().fg(theme::accent_tertiary());
            let ip = filtered[row].primary_address();
            known(ip.map(|ip| Line::styled(ip.to_string(), address)))
        })
        .max(39)
        .shrink_to(15);
    sheet
        .column("MAC", |row| {
            known(filtered[row].hardware_mac().map(ToString::to_string))
        })
        .rank(3);
    sheet
        .column("Network", |row| {
            known(screen.links.network_label(&filtered[row]))
        })
        .max(20)
        .rank(1);
    sheet
        .column("Uplink", |row| {
            known(screen.links.uplink_label(&filtered[row]))
        })
        .max(32)
        .rank(2);
    sheet
        .column("SSID", |row| {
            let radio = filtered[row].wireless.as_ref();
            known(radio.and_then(|radio| radio.ssid.clone()))
        })
        .max(20)
        .rank(5);
    sheet
        .column("Radio", |row| known(radio_label(&filtered[row])))
        .rank(6);
}

/// The band and channel of a wireless client.
fn radio_label(client: &Client) -> Option<String> {
    let radio = client.wireless.as_ref()?;
    let band = radio.frequency_ghz.map(|ghz| format!("{ghz} GHz"));
    let channel = radio.channel.map(|channel| format!("ch {channel}"));
    let parts: Vec<String> = band.into_iter().chain(channel).collect();
    (!parts.is_empty()).then(|| parts.join(" \u{00B7} "))
}

/// Marks a blocked client in the Type cell.
const BLOCKED_MARKER: &str = " \u{2298}";

/// The Type cell: the cursor, the client's kind, and a mark when it is
/// blocked.
fn type_cell(is_selected: bool, client: &Client) -> Line<'static> {
    let (kind, color) = if client.is_guest {
        ("Guest", theme::warning())
    } else {
        match client.client_type {
            ClientType::Wireless => ("WiFi", theme::accent_secondary()),
            ClientType::Wired => ("Wired", theme::text_secondary()),
            ClientType::Vpn => ("VPN", theme::accent_primary()),
            ClientType::Teleport => ("Teleport", theme::accent_tertiary()),
            _ => ("Unknown", theme::text_secondary()),
        }
    };
    let mut spans = vec![
        marker(is_selected),
        Span::styled(kind, Style::default().fg(color)),
    ];
    if client.blocked {
        spans.push(Span::styled(
            BLOCKED_MARKER,
            Style::default()
                .fg(theme::error())
                .add_modifier(Modifier::BOLD),
        ));
    }
    Line::from(spans)
}

/// How good the client's link is: the signal of a wireless one, and the
/// speed its switch port runs at for a wired one.
fn link_cell(links: &LinkIndex, client: &Client) -> Line<'static> {
    let signal = client
        .wireless
        .as_ref()
        .and_then(|wireless| wireless.signal_dbm);
    if let Some(dbm) = signal {
        return signal_bars::signal_reading(dbm);
    }
    known(links.port_speed(client).map(bytes_fmt::fmt_link_speed))
}

#[cfg(test)]
mod tests {
    use crate::tui::component::Component;
    use std::sync::Arc;

    use crossterm::event::{KeyCode, KeyEvent};
    use serde_json::json;
    use unifly_api::Client;

    use super::status_hints;
    use crate::tui::action::{Access, Action};
    use crate::tui::screens::clients::ClientsScreen;
    use crate::tui::screens::devices::fixtures::{client, network, switch, wireless};
    use crate::tui::table::render_lines;
    use crate::tui::widgets::click::{self, click_label};

    const NETWORK: &str = "11111111-1111-4111-8111-111111111111";

    /// A wired client on switch port 14 of sw-core, on the Render network.
    fn station() -> Arc<Client> {
        client(
            40,
            "dailies-review-station",
            &json!({
                "uplink_device_mac": "aa:bb:cc:dd:ee:02",
                "switch_port": 14,
                "network_id": NETWORK,
                "vlan": 20,
                "tx_bytes": 151_400_000_000_u64,
                "rx_bytes": 352_000_000_000_u64
            }),
        )
    }

    fn screen_of(clients: Vec<Arc<Client>>) -> ClientsScreen {
        let mut screen = ClientsScreen::new();
        screen.apply_action(&Action::AccessUpdated(Access {
            integration: true,
            session: true,
            live_events: true,
        }));
        screen.apply_action(&Action::DevicesUpdated(Arc::new(vec![switch(
            2, "sw-core", 24,
        )])));
        screen.apply_action(&Action::NetworksUpdated(Arc::new(vec![network(
            NETWORK, "Render", 20,
        )])));
        screen.apply_action(&Action::ClientsUpdated(Arc::new(clients)));
        screen
    }

    fn screen() -> ClientsScreen {
        screen_of(vec![station()])
    }

    fn draw(screen: &ClientsScreen, width: u16, height: u16) -> Vec<String> {
        render_lines(width, height, |frame, area| {
            screen.render_screen(frame, area);
        })
    }

    fn render(width: u16) -> String {
        draw(&screen(), width, 10).join("\n")
    }

    fn press(screen: &mut ClientsScreen, code: KeyCode) {
        screen.handle_key_input(KeyEvent::from(code));
    }

    /// What the status bar offers for the screen as it stands.
    fn hints(screen: &ClientsScreen) -> String {
        click::hint_text(&status_hints(screen))
    }

    #[test]
    fn tapping_a_row_selects_it_and_a_second_tap_opens_it() {
        let mut screen = screen_of(vec![
            station(),
            client(41, "edit-bay-render-node", &json!({})),
        ]);
        let row = "edit-bay-render-node";

        let rows = draw(&screen, 120, 12);
        screen.handle_mouse_input(click_label(&rows, row, row));
        assert_eq!(screen.selected_client_id(), Some("client-41".into()));
        assert!(!screen.detail_open);

        let rows = draw(&screen, 120, 12);
        screen.handle_mouse_input(click_label(&rows, row, row));
        assert!(screen.detail_open);
        assert_eq!(screen.detail_client_id, Some("client-41".into()));
    }

    #[test]
    fn a_wider_table_adds_network_and_uplink_and_then_the_mac() {
        let whole = [
            "Type ",
            "dailies-review-station",
            "151.4G",
            "352.0G",
            "Render",
            "sw-core port 14",
            "RX total",
        ];
        for width in [120, 183] {
            let text = render(width);
            for expected in whole {
                assert!(text.contains(expected), "missing {expected:?}:\n{text}");
            }
        }
        assert!(render(183).contains("82:8b:02:66:7c:28"));
    }

    #[test]
    fn a_network_or_uplink_renamed_after_the_first_draw_shows_whole() {
        let mut screen = screen();
        let first = draw(&screen, 183, 10).join("\n");
        assert!(first.contains("Render") && first.contains("sw-core"));

        let renamed = network(NETWORK, "Render farm, east", 20);
        screen.apply_action(&Action::NetworksUpdated(Arc::new(vec![renamed])));
        let renamed = switch(2, "sw-core-basement-rack", 24);
        screen.apply_action(&Action::DevicesUpdated(Arc::new(vec![renamed])));
        let text = draw(&screen, 183, 10).join("\n");
        assert!(text.contains("Render farm, east"), "{text}");
        assert!(text.contains("sw-core-basement-rack"), "{text}");
    }

    #[test]
    fn the_type_is_a_word_and_a_wired_client_shows_its_port_speed() {
        let screen = screen_of(vec![
            client(1, "alpha", &wireless(-55, "aa:bb:cc:dd:ee:02")),
            // Odd ports of the fixture switch run at a gigabit, and the
            // even ones have no link.
            client(
                2,
                "bravo",
                &json!({ "uplink_device_mac": "aa:bb:cc:dd:ee:02", "switch_port": 7 }),
            ),
            client(
                3,
                "charlie",
                &json!({ "uplink_device_mac": "aa:bb:cc:dd:ee:02", "switch_port": 8 }),
            ),
            client(4, "delta", &json!({ "is_guest": true })),
        ]);
        for width in [80, 183] {
            let rows = draw(&screen, width, 12);
            let row = |name: &str| {
                rows.iter()
                    .find(|row| row.contains(name))
                    .cloned()
                    .unwrap_or_default()
            };
            assert!(row("alpha").contains("WiFi "), "{rows:#?}");
            assert!(row("alpha").contains("▂▄▆  -55"), "{rows:#?}");
            assert!(row("bravo").contains("Wired "), "{rows:#?}");
            assert!(row("bravo").contains("1 Gbps"), "{rows:#?}");
            assert!(!row("charlie").contains("bps"), "{rows:#?}");
            assert!(row("delta").contains("Guest "), "{rows:#?}");
        }
    }

    #[test]
    fn a_very_wide_table_adds_the_radio_and_the_live_rates() {
        let mut fields = wireless(-55, "aa:bb:cc:dd:ee:02");
        fields["bandwidth"] = json!({ "tx_bytes_per_sec": 250_000, "rx_bytes_per_sec": 1_000_000 });
        let screen = screen_of(vec![client(1, "alpha", &fields)]);
        let wide = draw(&screen, 183, 10).join("\n");
        for expected in ["Harbor", "5 GHz · ch 44", "TX bps", "2M", "8M"] {
            assert!(wide.contains(expected), "missing {expected}:\n{wide}");
        }
        let narrow = draw(&screen, 100, 10).join("\n");
        assert!(!narrow.contains("TX bps"), "{narrow}");
        assert!(narrow.contains("TX total"), "{narrow}");
    }

    #[test]
    fn narrow_table_favours_names_over_the_mac() {
        let text = render(80);
        for expected in ["dailies-review-station", "10.40.20.40", "151.4G", "352.0G"] {
            assert!(text.contains(expected), "missing {expected:?}:\n{text}");
        }
        assert!(
            !text.contains("82:8b:02:66:7c:28"),
            "MAC at 80 columns:\n{text}"
        );
        assert!(!text.contains("Uplink"), "wide-only column at 80:\n{text}");
    }

    #[test]
    fn a_name_too_long_for_its_column_ends_in_an_ellipsis() {
        let text = draw(&screen(), 50, 10).join("\n");
        assert!(text.contains('…'), "{text}");
        assert!(text.contains("10.40.20.40"), "the address is cut:\n{text}");
    }

    #[test]
    fn unknown_traffic_is_a_dash_not_zero_bytes() {
        let screen = screen_of(vec![client(1, "quiet", &json!({}))]);
        let text = draw(&screen, 120, 10).join("\n");
        assert!(!text.contains("0B/0B"), "{text}");
    }

    #[test]
    fn a_client_without_a_mac_shows_and_copies_none() {
        // What an Integration VPN client is keyed by: its record's ID.
        let stand_in = "9b2f6c1e:7a3d:4c5b:8e9f:0a1b2c3d4e5f";
        let vpn = json!({ "client_type": "Vpn", "mac": stand_in, "ip": "10.40.70.5" });
        let mut screen = screen_of(vec![client(1, "selene-vpn", &vpn)]);

        let table = draw(&screen, 185, 12).join("\n");
        press(&mut screen, KeyCode::Enter);
        let detail = draw(&screen, 185, 40).join("\n");
        for text in [&table, &detail] {
            assert!(text.contains("MAC") && !text.contains("9b2f"), "{text}");
        }
        let copied: Vec<_> = screen.copyable().iter().map(|copy| copy.what).collect();
        assert_eq!(copied, ["IP"]);

        // The controller blocks, forgets, and keeps history by address.
        let bar = hints(&screen);
        for (key, name) in [('D', "diagnose"), ('b', "block"), ('F', "forget")] {
            assert!(!bar.contains(name), "{name} is offered: {bar}");
            let Some(Action::Notify(said)) = screen.handle_key_input(KeyCode::Char(key).into())
            else {
                panic!("{key} was not refused");
            };
            assert!(said.message.contains("has no MAC address"), "{said:?}");
        }

        screen.apply_action(&Action::SearchInput("9b2f".into()));
        assert!(
            screen.filtered_clients().is_empty(),
            "nothing shown says so"
        );
    }

    #[test]
    fn a_blocked_client_is_marked_in_the_table_and_b_offers_to_unblock() {
        let screen = screen_of(vec![
            client(1, "alpha", &json!({})),
            client(2, "bravo", &json!({ "blocked": true })),
        ]);
        let rows = draw(&screen, 100, 12);
        let row = |name: &str| rows.iter().find(|row| row.contains(name)).cloned();
        assert!(
            row("bravo").is_some_and(|row| row.contains('⊘')),
            "{rows:?}"
        );
        assert!(
            row("alpha").is_some_and(|row| !row.contains('⊘')),
            "{rows:?}"
        );
        assert!(hints(&screen).contains("b block"), "{}", hints(&screen));

        let mut screen = screen;
        screen.select(1);
        assert!(hints(&screen).contains("b unblock"), "{}", hints(&screen));
    }

    #[test]
    fn hints_only_offer_what_works_for_the_selected_client() {
        let mut screen = screen_of(vec![
            client(1, "alpha", &json!({})),
            client(2, "bravo", &wireless(-55, "aa:bb:cc:dd:ee:02")),
            client(3, "guest-phone", &json!({ "is_guest": true })),
        ]);
        let wired = hints(&screen);
        assert!(wired.contains("D diagnose"));
        assert!(matches!(
            screen.handle_key_input(KeyCode::Char('D').into()),
            Some(Action::DiagnoseClient(mac)) if Some(&mac) == screen.selected_client().map(|c| &c.mac)
        ));
        assert!(
            wired.contains("Enter detail") && wired.contains("F forget"),
            "{wired}"
        );
        assert!(
            !wired.contains("kick") && !wired.contains("authorize"),
            "{wired}"
        );

        screen.select(1);
        assert!(hints(&screen).contains("x kick"));
        screen.select(2);
        assert!(hints(&screen).contains("A authorize"));

        // Without a session the commands only it serves are not offered.
        screen.apply_action(&Action::AccessUpdated(Access {
            integration: true,
            ..Access::default()
        }));
        let cloud = hints(&screen);
        assert!(cloud.contains("b block"), "{cloud}");
        for dead in ["authorize", "fixed IP", "forget"] {
            assert!(!cloud.contains(dead), "{dead} is offered: {cloud}");
        }
        screen.apply_action(&Action::AccessUpdated(Access {
            integration: true,
            session: true,
            live_events: true,
        }));

        // With a detail open the bar is the detail's, and the screen
        // draws no hint row of its own in either mode.
        press(&mut screen, KeyCode::Enter);
        let bar = hints(&screen);
        assert!(!bar.contains("Enter detail"), "a dead Enter hint: {bar}");
        assert!(bar.contains("x kick") || bar.contains("b block"), "{bar}");
        assert!(bar.ends_with("Esc close"), "{bar}");
        let text = draw(&screen, 120, 24).join("\n");
        assert!(!text.contains("Esc close"), "a second hint bar:\n{text}");
    }

    #[test]
    fn the_blocked_filter_says_whether_it_is_loading_empty_or_unreadable() {
        let mut screen = screen_of(vec![client(1, "alpha", &json!({}))]);
        let note = |screen: &ClientsScreen| draw(screen, 100, 12).join("\n");

        screen.set_filter(crate::tui::action::ClientTypeFilter::Blocked);
        assert!(note(&screen).contains("Loading blocked clients"));

        screen.apply_action(&Action::BlockedClientsLoaded(Arc::new(Vec::new())));
        assert!(note(&screen).contains("No blocked clients"));

        screen.apply_action(&Action::BlockedClientsFailed(
            "no direct controller session".into(),
        ));
        let text = draw(&screen, 80, 12).join("\n");
        assert!(
            text.contains("Offline blocked clients are not listed: no direct controller session"),
            "{text}"
        );

        let offline = client(7, "banned-phone", &json!({ "blocked": true, "ip": null }));
        screen.apply_action(&Action::BlockedClientsLoaded(Arc::new(vec![offline])));
        let rows = draw(&screen, 100, 12);
        assert!(
            rows.iter()
                .any(|row| row.contains("banned-phone") && row.contains('\u{2298}')),
            "{rows:?}"
        );
        let bar = hints(&screen);
        assert!(
            bar.contains("b unblock") && bar.contains("F forget"),
            "{bar}"
        );
        assert!(!bar.contains("fixed IP") && !bar.contains("kick"), "{bar}");
    }

    #[test]
    fn the_title_and_filter_bar_say_what_is_listed() {
        let mut screen = screen_of(vec![
            client(1, "alpha", &json!({})),
            client(2, "bravo", &wireless(-55, "aa:bb:cc:dd:ee:02")),
        ]);
        let top = draw(&screen, 100, 10).join("\n");
        assert!(top.contains("Clients (2)"), "{top}");
        // The sort sits against the right edge, where it stays whatever
        // the filter strip says.
        let bar = top.lines().nth(1).unwrap_or_default();
        assert!(bar.trim_end().ends_with("s sort name ↑ │"), "{bar}");

        screen.set_search_query("bra");
        let top = draw(&screen, 100, 10).join("\n");
        assert!(top.contains("Clients (1/2) [\"bra\"]"), "{top}");
    }

    #[test]
    fn an_empty_table_says_why_instead_of_drawing_a_bare_header() {
        let waiting = ClientsScreen::new();
        let text = draw(&waiting, 80, 12).join("\n");
        assert!(text.contains("Waiting for the controller"), "{text}");
        assert!(!text.contains("Duration"), "a header over nothing:\n{text}");

        let mut screen = screen_of(Vec::new());
        let text = draw(&screen, 80, 12).join("\n");
        assert!(text.contains("No clients connected"), "{text}");

        screen = self::screen();
        press(&mut screen, KeyCode::Char('l'));
        let text = draw(&screen, 80, 12).join("\n");
        assert!(text.contains("No wireless clients connected"), "{text}");

        screen.set_search_query("zzz");
        let text = draw(&screen, 80, 12).join("\n");
        assert!(text.contains("No client matches \"zzz\""), "{text}");
    }

    #[test]
    fn the_detail_names_the_network_and_the_uplink_in_an_aligned_grid() {
        let mut screen = screen();
        press(&mut screen, KeyCode::Enter);
        let rows = draw(&screen, 80, 22);
        let text = rows.join("\n");

        for expected in [
            "dailies-review-station  ·  Wired",
            "Render (VLAN 20)",
            "sw-core port 14",
            "82:8b:02:66:7c:28",
            "no, from DHCP",
            "151.4G / 352.0G",
        ] {
            assert!(text.contains(expected), "missing {expected:?}:\n{text}");
        }
        assert!(!text.contains(NETWORK), "the raw network id:\n{text}");
        assert!(
            !text.contains("SSID"),
            "wireless rows on a wired client:\n{text}"
        );

        let column = |label: &str, value: &str| {
            let row = rows.iter().find(|row| row.contains(label))?;
            Some(row.find(value)? - row.find(label)?)
        };
        assert_eq!(
            column("Network ", "Render"),
            column("Uplink ", "sw-core port 14"),
            "values start in different columns:\n{text}"
        );
    }

    #[test]
    fn the_detail_opens_beside_the_table_where_there_is_room_and_under_it_otherwise() {
        let mut screen = screen_of(vec![station(), client(41, "edit-bay", &json!({}))]);
        press(&mut screen, KeyCode::Enter);
        let title = |rows: &[String]| {
            let found = rows
                .iter()
                .position(|row| row.contains("  ·  Wired \u{2500}"));
            found.unwrap_or_else(|| panic!("no detail: {rows:#?}"))
        };

        let wide = draw(&screen, 183, 30);
        assert!(wide[title(&wide)].contains(" Type "), "{wide:#?}");
        // Under the last client, with nothing between them.
        let narrow = draw(&screen, 118, 30);
        assert!(
            narrow[title(&narrow) - 1].contains("edit-bay"),
            "{narrow:#?}"
        );
    }

    #[test]
    fn a_wireless_detail_adds_the_radio_link() {
        let mut screen = screen_of(vec![client(7, "phone", &{
            let mut fields = wireless(-58, "aa:bb:cc:dd:ee:02");
            fields["hostname"] = json!("pixel-9");
            fields["os_name"] = json!("Android");
            fields
        })]);
        press(&mut screen, KeyCode::Enter);
        let text = draw(&screen, 120, 30).join("\n");
        for expected in [
            "phone  ·  Wireless",
            "Harbor",
            "-58 dBm",
            "44 (5 GHz)",
            "866 / 720 Mbps",
            "97%",
            "pixel-9",
            "Android",
            // Found by BSSID, since it reports no uplink MAC.
            "sw-core",
        ] {
            assert!(text.contains(expected), "missing {expected:?}:\n{text}");
        }
    }

    #[test]
    fn nothing_panics_at_tiny_sizes() {
        let mut screen = screen();
        for (width, height) in [(40, 10), (20, 5), (10, 3), (1, 1)] {
            draw(&screen, width, height);
        }
        press(&mut screen, KeyCode::Enter);
        for (width, height) in [(40, 10), (20, 5), (10, 3), (1, 1)] {
            draw(&screen, width, height);
        }
    }
}
