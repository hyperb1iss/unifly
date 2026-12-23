use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{Value, json};
use unifly_api::model::DnsPolicy;
use unifly_api::{CreateDnsPolicyRequest, EntityId};

use super::super::NetworksScreen;
use crate::tui::action::{Access, Action, NetworksSubTab, NotificationLevel, ServiceWrite};
use crate::tui::component::Component;
use crate::tui::table::render_lines;
use crate::tui::widgets::click::{self, click_label};

fn record(id: &str, fields: &Value) -> Arc<DnsPolicy> {
    let mut record = json!({
        "id": id, "policy_type": "ARecord", "enabled": true,
        "domain": format!("{id}.studio.example"), "value": "10.40.20.5",
        "ttl_seconds": 300, "origin": "UserDefined",
    });
    if let (Some(record), Some(fields)) = (record.as_object_mut(), fields.as_object()) {
        record.extend(fields.clone());
    }
    Arc::new(serde_json::from_value(record).expect("DNS record fixture"))
}

fn press(screen: &mut NetworksScreen, code: KeyCode) -> Option<Action> {
    screen.handle_key_input(KeyEvent::new(code, KeyModifiers::NONE))
}

fn type_text(screen: &mut NetworksScreen, text: &str) {
    for ch in text.chars() {
        press(screen, KeyCode::Char(ch));
    }
}

fn dns_screen(records: Vec<Arc<DnsPolicy>>) -> NetworksScreen {
    let mut screen = NetworksScreen::new();
    screen.apply_action(&Action::AccessUpdated(Access {
        integration: true,
        session: true,
        live_events: true,
    }));
    screen.apply_action(&Action::DnsPoliciesUpdated(Arc::new(records)));
    let action = press(&mut screen, KeyCode::Char('l'));
    assert!(matches!(
        action,
        Some(Action::NetworksSubTab(NetworksSubTab::Dns))
    ));
    screen
}

fn draw(screen: &NetworksScreen, width: u16, height: u16) -> String {
    render_lines(width, height, |frame, area| screen.render(frame, area)).join("\n")
}

/// The request a filled form sends, or the text of the form that kept it.
fn submit(screen: &mut NetworksScreen) -> Result<CreateDnsPolicyRequest, String> {
    match press(screen, KeyCode::Enter) {
        Some(Action::ServiceWrite(ServiceWrite::CreateDns(request))) => Ok(*request),
        other => {
            assert!(other.is_none(), "{other:?}");
            Err(draw(screen, 100, 24))
        }
    }
}

/// Open the form, step to the type `steps` along, and fill the fields
/// under it in order.
fn fill(screen: &mut NetworksScreen, steps: usize, fields: &[&str]) {
    press(screen, KeyCode::Char('c'));
    for _ in 0..steps {
        press(screen, KeyCode::Right);
    }
    for text in fields {
        press(screen, KeyCode::Tab);
        screen.handle_key_input(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        type_text(screen, text);
    }
}

#[test]
fn records_show_what_they_answer_with_and_a_disabled_one_is_marked() {
    let screen = dns_screen(vec![
        record("nas", &json!({})),
        record("old", &json!({ "enabled": false })),
        record(
            "ldap",
            &json!({
                "policy_type": "SrvRecord", "domain": "studio.example", "ttl_seconds": null,
                "value": "dir.studio.example service=_ldap._tcp port=389",
                "server_domain": "dir.studio.example", "service": "_ldap", "protocol": "_tcp",
                "port": 389, "priority": 10, "weight": 5,
            }),
        ),
    ]);
    let text = draw(&screen, 100, 12);
    assert!(text.contains("DNS (3)"), "{text}");
    let row = |label: &str| {
        text.lines()
            .find(|line| line.contains(label))
            .unwrap_or_else(|| panic!("no {label} row:\n{text}"))
            .to_owned()
    };
    for shown in ["10.40.20.5", "5m", "\u{2713}"] {
        assert!(row("nas.").contains(shown), "{shown}: {text}");
    }
    assert!(row("old.").contains('\u{2717}'), "{text}");
    // The name a client looks up, and the host and port it gets.
    assert!(
        row("_ldap._tcp.studio.example").contains("dir.studio.example:389"),
        "{text}"
    );
    assert!(!text.contains("service="), "{text}");
}

#[test]
fn search_finds_a_record_by_name_answer_type_or_any_spelling_of_its_address() {
    let mut screen = dns_screen(vec![
        record("nas", &json!({})),
        record(
            "color",
            &json!({ "policy_type": "AaaaRecord", "value": "2001:db8::21" }),
        ),
    ]);
    for (query, found) in [
        ("NAS", "nas"),
        ("10.40", "nas"),
        ("aaaa", "color"),
        ("2001:0db8:0:0::21", "color"),
    ] {
        screen.apply_action(&Action::SearchInput(query.into()));
        let rows: Vec<&str> = screen
            .dns
            .rows()
            .iter()
            .map(|r| r.domain.as_str())
            .collect();
        assert_eq!(rows, [format!("{found}.studio.example")], "{query}");
    }
    assert!(draw(&screen, 100, 12).contains("DNS (1/2)"));

    screen.apply_action(&Action::SearchInput("zzz".into()));
    let text = draw(&screen, 100, 12);
    assert!(text.contains("No DNS record matches \"zzz\""), "{text}");
    screen.apply_action(&Action::CloseSearch);
    assert_eq!(screen.dns.rows().len(), 2);
}

#[test]
fn switching_and_deleting_ask_first_and_say_what_it_costs() {
    let mut screen = dns_screen(vec![record("nas", &json!({}))]);
    assert_eq!(
        click::hint_text(&screen.hints()),
        "Enter detail  E disable  c new  D delete"
    );

    let Some(Action::ShowConfirm(confirm)) = press(&mut screen, KeyCode::Char('E')) else {
        panic!("a switch asks first");
    };
    assert_eq!(confirm.prompt, "Disable A record nas.studio.example?");
    assert!(
        confirm.detail.as_deref().is_some_and(|d| d.contains("5m")),
        "{confirm:?}"
    );
    assert!(matches!(
        *confirm.action,
        Action::ServiceWrite(ServiceWrite::SetDnsEnabled { on: false, .. })
    ));

    let Some(Action::ShowConfirm(confirm)) = press(&mut screen, KeyCode::Char('D')) else {
        panic!("a delete asks first");
    };
    assert!(confirm.prompt.starts_with("Delete A record nas"));
    assert!(matches!(
        *confirm.action,
        Action::ServiceWrite(ServiceWrite::DeleteDns(_))
    ));
}

#[test]
fn a_record_the_controller_manages_is_refused_here() {
    let mut screen = dns_screen(vec![record("nas", &json!({ "origin": "SystemDefined" }))]);
    assert_eq!(click::hint_text(&screen.hints()), "Enter detail  c new");
    for key in ['E', 'D'] {
        let action = press(&mut screen, KeyCode::Char(key));
        assert!(
            matches!(&action, Some(Action::Notify(n)) if n.level == NotificationLevel::Warning),
            "{key}: {action:?}"
        );
    }
}

#[test]
fn the_detail_names_the_host_at_an_address() {
    let mut screen = dns_screen(vec![record("nas", &json!({}))]);
    press(&mut screen, KeyCode::Enter);
    // Nothing is known about hosts yet, so none is claimed to be missing.
    assert!(!draw(&screen, 100, 20).contains("nothing online"));

    let client = |ip: &str| {
        Action::ClientsUpdated(Arc::new(vec![Arc::new(
            serde_json::from_value(json!({
                "id": "c1", "mac": "aa:bb:cc:00:11:22", "ip": ip, "name": "vault",
                "hostname": null, "client_type": "Wired", "connected_at": null,
                "uplink_device_id": null, "uplink_device_mac": null, "switch_port": null,
                "network_id": null, "vlan": null, "wireless": null, "guest_auth": null,
                "is_guest": false, "tx_bytes": null, "rx_bytes": null, "bandwidth": null,
                "os_name": null, "device_class": null, "use_fixedip": false,
                "fixed_ip": null, "blocked": false
            }))
            .expect("client fixture"),
        )]))
    };
    screen.apply_action(&client("10.40.20.5"));
    assert!(draw(&screen, 100, 20).contains("vault"));
    screen.apply_action(&client("10.40.20.6"));
    assert!(draw(&screen, 100, 20).contains("nothing online has it"));
}

#[test]
fn an_empty_tab_says_why() {
    let mut screen = dns_screen(Vec::new());
    assert!(draw(&screen, 100, 12).contains("Press c to add one"));
    assert_eq!(click::hint_text(&screen.hints()), "c new");

    screen.apply_action(&Action::AccessUpdated(Access {
        integration: false,
        session: true,
        live_events: true,
    }));
    assert!(draw(&screen, 100, 12).contains("Add an API key"));
    assert!(screen.hints().is_empty());
    let refused = press(&mut screen, KeyCode::Char('c'));
    assert!(matches!(refused, Some(Action::Notify(_))), "{refused:?}");
    assert!(!screen.captures_input());
}

#[test]
fn the_form_asks_for_what_the_type_takes() {
    let mut screen = dns_screen(Vec::new());
    press(&mut screen, KeyCode::Char('c'));
    assert!(screen.captures_input());
    let text = draw(&screen, 100, 24);
    assert!(text.contains("\u{2039} A \u{203A}") && text.contains("Address"));
    assert!(text.contains("TTL") && !text.contains("Priority"), "{text}");

    // MX: a priority instead of a TTL. SRV sits two types further on.
    for _ in 0..3 {
        press(&mut screen, KeyCode::Right);
    }
    let text = draw(&screen, 100, 24);
    assert!(
        text.contains("Mail server") && text.contains("Priority"),
        "{text}"
    );
    assert!(!text.contains("TTL  "), "{text}");
    press(&mut screen, KeyCode::Char(' '));
    press(&mut screen, KeyCode::Char(' '));
    let text = draw(&screen, 100, 24);
    for label in ["Service", "Transport", "Server", "Port", "Weight"] {
        assert!(text.contains(label), "missing {label}:\n{text}");
    }
    // Stepping back from the first type wraps to the last.
    for _ in 0..6 {
        press(&mut screen, KeyCode::Left);
    }
    assert!(draw(&screen, 100, 24).contains("Forward"));
}

#[test]
fn a_filled_form_sends_the_record_it_shows() {
    let mut screen = dns_screen(Vec::new());
    fill(&mut screen, 0, &["NAS.Studio.Example.", "10.40.20.5"]);
    let request = submit(&mut screen).expect("an A record");
    assert_eq!(request.domain.as_deref(), Some("nas.studio.example"));
    assert_eq!(request.value.as_deref(), Some("10.40.20.5"));
    assert_eq!(request.ttl_seconds, Some(3600));
    assert!(request.enabled);
    assert_eq!((request.priority, request.port), (None, None));

    let mut screen = dns_screen(Vec::new());
    // The underscores are the convention, so they are filled in.
    fill(
        &mut screen,
        5,
        &["ldap", "tcp", "studio.example", "dir.studio.example", "389"],
    );
    let request = submit(&mut screen).expect("an SRV record");
    assert_eq!(request.service.as_deref(), Some("_ldap"));
    assert_eq!(request.protocol.as_deref(), Some("_tcp"));
    assert_eq!(
        (request.port, request.priority, request.weight),
        (Some(389), Some(10), Some(0))
    );
    assert_eq!(request.ttl_seconds, None, "an SRV record has no TTL here");
}

#[test]
fn a_draft_the_controller_would_refuse_stays_open_with_the_reason() {
    let existing = vec![record("nas", &json!({}))];
    for (steps, fields, reason) in [
        (0, vec![""], "Enter a name"),
        (0, vec!["bad name!"], "letters, digits, and hyphens"),
        (0, vec!["10.0.0.1"], "This is an address"),
        (0, vec!["a.example", "10.0.0"], "Enter an IPv4 address"),
        (0, vec!["a.example", "2001:db8::1"], "takes an AAAA record"),
        (1, vec!["a.example", "10.0.0.1"], "takes an A record"),
        (0, vec!["a.example", "10.0.0.1", "90000"], "from 0 to 86400"),
        (2, vec!["a.example", "a.example"], "cannot point at itself"),
        (4, vec!["a.example", "one, two"], "in double quotes"),
        (6, vec!["a.example", "dns.example"], "DNS server's address"),
        (
            0,
            vec!["nas.studio.example", "10.40.20.5"],
            "nas.studio.example already answers with 10.40.20.5",
        ),
    ] {
        let mut screen = dns_screen(existing.clone());
        fill(&mut screen, steps, &fields);
        let kept = submit(&mut screen).expect_err(reason);
        assert!(kept.contains(reason), "{fields:?}: no {reason:?}\n{kept}");
        assert!(screen.captures_input());
    }
}

/// A name is the same in any case and with or without the root's dot, and
/// so is a host a record points at. An address has many spellings.
#[test]
fn a_record_that_is_there_under_another_spelling_is_a_duplicate() {
    for (existing, steps, fields) in [
        (
            json!({ "domain": "NAS.Studio.Example." }),
            0,
            vec!["nas.studio.example", "10.40.20.5"],
        ),
        (
            json!({ "policy_type": "AaaaRecord", "value": "2001:0DB8:0::21" }),
            1,
            vec!["nas.studio.example", "2001:db8::21"],
        ),
        (
            json!({ "policy_type": "CnameRecord", "value": "Files.Studio.Example." }),
            2,
            vec!["nas.studio.example", "files.studio.example"],
        ),
    ] {
        let mut screen = dns_screen(vec![record("nas", &existing)]);
        fill(&mut screen, steps, &fields);
        let kept = submit(&mut screen).expect_err("a duplicate");
        assert!(kept.contains("already answers with"), "{existing}\n{kept}");
    }
    // Another answer under the same name is a record of its own.
    let mut screen = dns_screen(vec![record("nas", &json!({}))]);
    fill(&mut screen, 0, &["nas.studio.example", "10.40.20.6"]);
    submit(&mut screen).expect("a second address");
}

#[test]
fn an_alias_may_live_a_week_and_other_records_a_day() {
    let mut screen = dns_screen(Vec::new());
    fill(&mut screen, 2, &["a.example", "b.example", "604800"]);
    let request = submit(&mut screen).expect("a week is fine for an alias");
    assert_eq!(request.ttl_seconds, Some(604_800));
}

#[test]
fn the_form_locks_while_saving_and_closes_over_the_new_record() {
    let mut screen = dns_screen(vec![record("nas", &json!({}))]);
    fill(&mut screen, 0, &["zeta.studio.example", "10.40.20.9"]);
    let request = submit(&mut screen).expect("a valid record");
    let sent = Action::ServiceWrite(ServiceWrite::CreateDns(Box::new(request)));
    screen.apply_action(&sent);
    assert!(draw(&screen, 100, 24).contains("Saving"));
    press(&mut screen, KeyCode::Esc);
    assert!(screen.captures_input(), "a sent draft waits for its answer");

    screen.apply_action(&Action::ServiceCreated(
        Err("the controller said no".into()),
    ));
    assert!(draw(&screen, 100, 24).contains("the controller said no"));
    assert!(screen.captures_input());

    screen.apply_action(&sent);
    screen.apply_action(&Action::DnsPoliciesUpdated(Arc::new(vec![
        record("nas", &json!({})),
        record("zeta", &json!({})),
    ])));
    screen.apply_action(&Action::ServiceCreated(Ok(Some(EntityId::from("zeta")))));
    assert!(!screen.captures_input());
    let selected = screen.dns.selected().map(|r| r.domain.clone());
    assert_eq!(selected.as_deref(), Some("zeta.studio.example"));
}

/// A record the controller took but does not list may turn up minutes
/// later, when the cursor is on something else that `E` is about to
/// switch.
#[test]
fn a_new_record_that_is_listed_late_does_not_take_the_cursor() {
    let mut screen = dns_screen(vec![record("nas", &json!({}))]);
    fill(&mut screen, 0, &["zeta.studio.example", "10.40.20.9"]);
    let request = submit(&mut screen).expect("a valid record");
    screen.apply_action(&Action::ServiceWrite(ServiceWrite::CreateDns(Box::new(
        request,
    ))));
    screen.apply_action(&Action::ServiceCreated(Ok(Some(EntityId::from("zeta")))));
    screen.apply_action(&Action::DnsPoliciesUpdated(Arc::new(vec![
        record("nas", &json!({})),
        record("zeta", &json!({})),
    ])));
    let selected = screen.dns.selected().map(|r| r.domain.clone());
    assert_eq!(selected.as_deref(), Some("nas.studio.example"));
}

#[test]
fn a_tab_opens_by_tap_and_a_new_controller_keeps_the_tab_and_nothing_else() {
    let mut screen = dns_screen(vec![record("nas", &json!({}))]);
    press(&mut screen, KeyCode::Char('l'));
    let rows = render_lines(100, 12, |frame, area| screen.render(frame, area));
    let action = screen.handle_mouse_input(click_label(&rows, "DNS", "DNS"));
    assert!(matches!(
        action,
        Some(Action::NetworksSubTab(NetworksSubTab::Dns))
    ));

    press(&mut screen, KeyCode::Char('c'));
    screen.apply_action(&Action::ControllerChanged);
    assert!(!screen.captures_input() && screen.dns.all().is_empty());
    assert!(draw(&screen, 100, 12).contains("Waiting for the controller"));
}
