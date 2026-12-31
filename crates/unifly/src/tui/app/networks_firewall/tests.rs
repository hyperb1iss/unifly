use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::json;

use unifly_api::{
    Command, Controller, CreateNetworkRequest, DemoFleetOptions, DhcpUpdate, Network,
    UpdateNetworkRequest,
};

use super::{reference_summary, state_accepts_writes};
use crate::config::DemoConfig;
use crate::sanitizer::Sanitizer;
use crate::tui::action::{Action, ConfirmRequest, NetworksSubTab};
use crate::tui::app::App;
use crate::tui::screen::ScreenId;

/// An App on the Networks screen of a connected demo fleet, holding the
/// fleet's networks as the data bridge would deliver them.
async fn networks_app() -> (App, Controller) {
    let demo = Controller::demo(DemoFleetOptions::default());
    demo.connect().await.expect("demo fleet connects");
    let mut app = App::new(Some(demo.clone()), None, false, true);
    app.active_screen = ScreenId::Networks;
    sync(&mut app, &demo);
    (app, demo)
}

/// Hand the screens the store's networks, as the data bridge does.
fn sync(app: &mut App, demo: &Controller) {
    app.process_action(&Action::NetworksUpdated(demo.networks_snapshot()))
        .expect("networks");
}

/// Press a key on what is drawn.
fn press(app: &mut App, code: KeyCode) {
    screen(app);
    let key = KeyEvent::new(code, KeyModifiers::NONE);
    if let Some(action) = app.handle_key_event(key).expect("key") {
        app.process_action(&action).expect("action");
    }
}

fn type_text(app: &mut App, text: &str) {
    for ch in text.chars() {
        press(app, KeyCode::Char(ch));
    }
}

/// Process queued actions until one matches `done`, which is processed
/// too.
async fn run_until(app: &mut App, done: impl Fn(&Action) -> bool) -> Action {
    loop {
        let action = tokio::time::timeout(Duration::from_secs(10), app.action_rx.recv())
            .await
            .expect("the app reports back")
            .expect("the action channel stays open");
        app.process_action(&action).expect("action");
        if done(action.inner()) {
            return action;
        }
    }
}

fn screen(app: &mut App) -> String {
    app.frame(100, 30).join("\n")
}

fn network<'a>(networks: &'a [Arc<Network>], name: &str) -> &'a Arc<Network> {
    networks
        .iter()
        .find(|network| network.name == name)
        .unwrap_or_else(|| panic!("the fleet has a {name} network"))
}

/// Put the cursor on the network called `name`.
fn select(app: &mut App, demo: &Controller, name: &str) {
    let ordered = crate::cli::commands::util::order::networks(&demo.networks_snapshot());
    let row = ordered
        .iter()
        .position(|network| network.name == name)
        .unwrap_or_else(|| panic!("{name} is listed"));
    press(app, KeyCode::Char('g'));
    for _ in 0..row {
        press(app, KeyCode::Char('j'));
    }
}

/// Open the edit form on the network called `name`.
fn edit(app: &mut App, demo: &Controller, name: &str) {
    select(app, demo, name);
    press(app, KeyCode::Char('e'));
}

/// Press `D` on the network called `name` and return the question the
/// reference check ends in.
async fn ask_to_delete(app: &mut App, demo: &Controller, name: &str) -> ConfirmRequest {
    select(app, demo, name);
    press(app, KeyCode::Char('D'));
    match run_until(app, |action| matches!(action, Action::ShowConfirm(_))).await {
        Action::ShowConfirm(confirm) => confirm,
        _ => unreachable!("run_until returns the match"),
    }
}

#[tokio::test]
async fn a_refused_save_keeps_the_form_and_a_good_one_closes_it_on_fresh_data() {
    let (mut app, demo) = networks_app().await;
    let render_vlan = network(&demo.networks_snapshot(), "Render")
        .vlan_id
        .expect("a VLAN");
    edit(&mut app, &demo, "Studio");

    // Render's VLAN is taken, which only the controller can know.
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    type_text(&mut app, &render_vlan.to_string());
    press(&mut app, KeyCode::Enter);
    assert!(app.asked().is_some(), "a VLAN change asks first");
    press(&mut app, KeyCode::Char('y'));
    assert!(
        screen(&mut app).contains("Saving\u{2026}"),
        "the form says it is saving while the controller has the draft"
    );
    run_until(&mut app, |action| {
        matches!(action, Action::NetworkEditResult(_))
    })
    .await;

    let text = screen(&mut app);
    assert!(
        text.contains("Edit network: Studio"),
        "the form is open:\n{text}"
    );
    assert!(text.contains("by Render"), "{text}");
    assert!(
        app.notices.is_empty(),
        "the failure shows in the form, not a toast"
    );

    // Fix the draft: a free VLAN and a new name.
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    type_text(&mut app, "77");
    press(&mut app, KeyCode::BackTab);
    type_text(&mut app, " B");
    press(&mut app, KeyCode::Enter);
    assert!(app.asked().is_some(), "a VLAN change asks first");
    press(&mut app, KeyCode::Char('y'));
    run_until(&mut app, |action| matches!(action, Action::Notify(_))).await;

    let saved = demo.networks_snapshot();
    assert_eq!(network(&saved, "Studio B").vlan_id, Some(77));
    sync(&mut app, &demo);
    let text = screen(&mut app);
    assert!(!text.contains("Edit network"), "the form closed:\n{text}");
    assert!(text.contains("Saved Studio B"), "{text}");
    assert!(
        text.contains("Studio B"),
        "the table shows the new name:\n{text}"
    );
}

/// A redacting form opens on stand-ins. Editing one part of a field must
/// not send the controller the stand-in in the rest of it, whatever the
/// network's record has come to say while the form was open.
#[tokio::test]
async fn a_redacted_address_is_saved_as_the_real_one() {
    let (_, demo) = networks_app().await;
    let update = |name: &str, update: UpdateNetworkRequest| Command::UpdateNetwork {
        id: network(&demo.networks_snapshot(), name).id.clone(),
        update,
    };
    let public = |server: &str, subnet: &str| {
        let dhcp = DhcpUpdate {
            range_start: None,
            range_stop: None,
            dns_servers: Some(vec![server.into()]),
        };
        let studio = UpdateNetworkRequest {
            dhcp: Some(dhcp),
            ..UpdateNetworkRequest::default()
        };
        let render = UpdateNetworkRequest {
            subnet: Some(subnet.into()),
            dhcp_enabled: Some(false),
            ..UpdateNetworkRequest::default()
        };
        [update("Studio", studio), update("Render", render)]
    };
    for command in public("8.8.8.8", "8.8.4.1/28") {
        demo.execute(command).await.expect("a public address");
    }
    let sanitizer = Arc::new(Sanitizer::new(&DemoConfig {
        enabled: true,
        ..DemoConfig::default()
    }));
    let mut app = App::new(Some(demo.clone()), Some(sanitizer.clone()), false, true);
    app.active_screen = ScreenId::Networks;
    app.process_action(&Action::NetworksUpdated(
        sanitizer.sanitize_networks(&demo.networks_snapshot()),
    ))
    .expect("networks");

    for (name, field, typed) in [("Studio", 7, ", 10.0.0.2"), ("Render", 2, "\u{8}7")] {
        edit(&mut app, &demo, name);
        for _ in 0..field {
            press(&mut app, KeyCode::Tab);
        }
        for ch in typed.chars() {
            press(
                &mut app,
                if ch == '\u{8}' {
                    KeyCode::Backspace
                } else {
                    KeyCode::Char(ch)
                },
            );
        }
        let form = screen(&mut app);
        assert!(!form.contains("8.8."), "{form}");
        let [studio, render] = public("9.9.9.9", "9.9.8.1/28");
        demo.execute(if name == "Studio" { studio } else { render })
            .await
            .expect("another admin's change");
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Char('y'));
        run_until(&mut app, |action| matches!(action, Action::Notify(_))).await;
    }

    let saved = demo.networks_snapshot();
    let dhcp = network(&saved, "Studio").dhcp.clone().expect("DHCP");
    let servers: Vec<String> = dhcp.dns_servers.iter().map(ToString::to_string).collect();
    assert_eq!(servers, ["8.8.8.8", "10.0.0.2"]);
    let render = network(&saved, "Render");
    assert_eq!(render.gateway_ip, Some(Ipv4Addr::new(8, 8, 4, 1)));
    assert_eq!(render.subnet.as_deref(), Some("8.8.4.0/27"));
}

/// The same for a network made with addresses copied off the screens.
#[tokio::test]
async fn a_network_made_with_masked_addresses_gets_the_real_ones() {
    let (_, demo) = networks_app().await;
    let sanitizer = Arc::new(Sanitizer::new(&DemoConfig::default()));
    let shown = |ip: &str| {
        let masked = sanitizer.sanitize_ip(ip.parse().expect("address"));
        assert_ne!(masked.to_string(), ip);
        masked
    };
    let request: CreateNetworkRequest = serde_json::from_value(json!({
        "name": "Lab", "vlan_id": 77, "management": "Gateway",
        "subnet": format!("{}/28", shown("8.8.4.1")),
        "dhcp_range_start": shown("8.8.4.3"), "dhcp_range_stop": shown("8.8.4.9"),
        "dns_servers": [shown("8.8.8.8"), "10.0.0.2"],
        "dhcp_enabled": true, "enabled": true,
        "isolation_enabled": false, "internet_access_enabled": true,
    }))
    .expect("a network request");
    let mut app = App::new(Some(demo.clone()), Some(sanitizer), false, true);
    app.process_action(&Action::NetworkCreate(Box::new(request)))
        .expect("create");
    run_until(&mut app, |action| {
        matches!(action, Action::NetworkEditResult(_))
    })
    .await;

    let made = network(&demo.networks_snapshot(), "Lab").clone();
    assert_eq!(made.gateway_ip, Some(Ipv4Addr::new(8, 8, 4, 1)));
    let dhcp = made.dhcp.clone().expect("DHCP");
    let range = [dhcp.range_start, dhcp.range_stop].map(|bound| bound.map(|ip| ip.to_string()));
    assert_eq!(range, [Some("8.8.4.3".into()), Some("8.8.4.9".into())]);
    let servers: Vec<String> = dhcp.dns_servers.iter().map(ToString::to_string).collect();
    assert_eq!(servers, ["8.8.8.8", "10.0.0.2"]);
}

/// The name field opens on the stand-in. Left alone it is not sent, and
/// edited in part it is refused in the form.
#[tokio::test]
async fn a_name_edited_from_a_masked_one_is_not_saved() {
    let (_, demo) = networks_app().await;
    let sanitizer = Arc::new(Sanitizer::new(&DemoConfig {
        enabled: true,
        redact_names: vec!["Render".into()],
        ..DemoConfig::default()
    }));
    // Shown as Moonbeam, which sorts where Render does.
    let networks = sanitizer.sanitize_networks(&demo.networks_snapshot());
    let mut app = App::new(Some(demo.clone()), Some(sanitizer), false, true);
    app.active_screen = ScreenId::Networks;
    app.process_action(&Action::NetworksUpdated(networks))
        .expect("networks");
    let answered = |action: &Action| matches!(action, Action::NetworkEditResult(_));

    edit(&mut app, &demo, "Render");
    type_text(&mut app, " B");
    press(&mut app, KeyCode::Enter);
    run_until(&mut app, answered).await;
    let text = screen(&mut app);
    assert!(text.contains("masked by --demo"), "{text}");
    assert!(text.contains("Edit network"), "the draft stays:\n{text}");

    press(&mut app, KeyCode::Esc);
    edit(&mut app, &demo, "Render");
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, "1");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('y'));
    run_until(&mut app, answered).await;
    let saved = demo.networks_snapshot();
    assert_eq!(network(&saved, "Render").vlan_id, Some(201));
}

#[tokio::test]
async fn a_save_without_a_connection_is_refused_in_the_form() {
    let (mut app, demo) = networks_app().await;
    edit(&mut app, &demo, "Studio");
    type_text(&mut app, " B");
    demo.disconnect().await;

    press(&mut app, KeyCode::Enter);
    run_until(&mut app, |action| {
        matches!(action, Action::NetworkEditResult(_))
    })
    .await;

    let text = screen(&mut app);
    assert!(
        text.contains("not connected, so nothing was sent"),
        "{text}"
    );
    assert!(text.contains("Studio B"), "the draft is intact:\n{text}");
}

#[tokio::test]
async fn a_created_network_shows_up_and_deleting_it_names_what_uses_it() {
    let (mut app, demo) = networks_app().await;
    app.process_action(&Action::AccessUpdated(crate::tui::action::Access {
        integration: true,
        session: true,
        live_events: false,
    }))
    .expect("access");

    press(&mut app, KeyCode::Char('c'));
    type_text(&mut app, "Stage");
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, "60");
    press(&mut app, KeyCode::Enter);
    run_until(&mut app, |action| matches!(action, Action::Notify(_))).await;
    let created = network(&demo.networks_snapshot(), "Stage").id.clone();
    sync(&mut app, &demo);
    assert!(screen(&mut app).contains("Created network Stage"));

    // Nothing uses the new network; Studio carries clients. The delete
    // is forced only where the question listed what it takes with it.
    for (name, expected, forced) in [
        ("Studio", "clients", true),
        ("Stage", "Nothing uses it", false),
    ] {
        let confirm = ask_to_delete(&mut app, &demo, name).await;
        assert_eq!(confirm.prompt, format!("Delete network {name}?"));
        let detail = confirm.detail.unwrap_or_default();
        assert!(detail.contains(expected), "{detail}");
        assert!(detail.contains("cannot be undone"), "{detail}");
        let Action::Run { command, .. } = *confirm.action else {
            panic!("yes runs the delete");
        };
        assert!(
            matches!(*command, Command::DeleteNetwork { force, .. } if force == forced),
            "{name}: {command:?}"
        );
        assert!(
            !app.notices
                .messages()
                .iter()
                .any(|message| message.starts_with("Checking")),
            "the checking toast is gone"
        );
        press(&mut app, KeyCode::Char('n'));
    }

    ask_to_delete(&mut app, &demo, "Stage").await;
    press(&mut app, KeyCode::Char('y'));
    run_until(&mut app, |action| {
        matches!(action, Action::OpFinished { .. })
    })
    .await;
    assert!(
        demo.networks_snapshot()
            .iter()
            .all(|network| network.id != created),
        "the network is gone from the controller"
    );
}

/// A question can quote an error, and an error names the controller.
#[tokio::test]
async fn a_failed_delete_check_does_not_name_the_controller_under_redaction() {
    use crate::tui::app::firewall::tests::{SITE, controller, mount_refresh, page};
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    // Its own server, so that dropping it closes the port.
    let server = MockServer::builder().start().await;
    let networks = json!({
        "id": "7f3b1f3e-0000-4000-8000-000000000001", "name": "Studio", "enabled": true,
        "vlanId": 20, "management": "GATEWAY", "default": false,
        "metadata": { "origin": "USER_DEFINED" },
    });
    Mock::given(method("GET"))
        .and(path(format!(
            "/proxy/network/integration/v1/sites/{SITE}/networks"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(page(&[networks])))
        .mount(&server)
        .await;
    mount_refresh(&server).await;
    let controller = controller(&server).await;
    controller.full_refresh().await.expect("refresh");
    let host = controller.config().url.host_str().expect("host").to_owned();
    let sanitizer = Arc::new(Sanitizer::new(&DemoConfig::default()));
    let mut app = App::new(Some(controller.clone()), Some(sanitizer), false, true);
    app.active_screen = ScreenId::Networks;
    sync(&mut app, &controller);
    drop(server);

    press(&mut app, KeyCode::Char('D'));
    let checked = run_until(&mut app, |action| {
        matches!(action, Action::NetworkDeleteChecked { .. })
    })
    .await;
    let Action::NetworkDeleteChecked { confirm, .. } = checked.inner() else {
        unreachable!();
    };
    let detail = confirm.detail.as_deref().expect("the reason");
    assert!(detail.contains("could not be checked"), "{detail}");
    assert!(
        detail.contains("controller.example") && !detail.contains(&host),
        "{detail}"
    );
}

/// The reference check takes a moment. What the user does in that moment
/// must not be answered by a delete question they have not read.
#[tokio::test]
async fn a_delete_check_that_comes_back_to_something_else_does_not_ask() {
    let (mut app, demo) = networks_app().await;
    let checked = "Checked what uses Studio. Press D on it again to delete it.";
    let after_the_check = |app: &App| {
        (
            app.asked().is_some(),
            app.notices.latest().map(|toast| toast.message.clone()),
        )
    };

    // Typing a new network's name while the check is out: the `y` in
    // "Lobby" belongs to the form, not to a delete question.
    select(&mut app, &demo, "Studio");
    press(&mut app, KeyCode::Char('D'));
    press(&mut app, KeyCode::Char('c'));
    type_text(&mut app, "Lobby");
    run_until(&mut app, |action| matches!(action, Action::Notify(_))).await;
    assert_eq!(after_the_check(&app), (false, Some(checked.to_owned())));
    let text = screen(&mut app);
    assert!(
        text.contains("Lobby"),
        "every key reached the form:\n{text}"
    );
    press(&mut app, KeyCode::Esc);

    // The cursor moved to another network.
    select(&mut app, &demo, "Studio");
    press(&mut app, KeyCode::Char('D'));
    select(&mut app, &demo, "Render");
    run_until(&mut app, |action| matches!(action, Action::Notify(_))).await;
    assert_eq!(after_the_check(&app), (false, Some(checked.to_owned())));

    // Another sub-tab of the same screen, where `y` copies and `D` deletes
    // something else. The cursor under it is still on Studio.
    for steps in 1..NetworksSubTab::ALL.len() {
        select(&mut app, &demo, "Studio");
        press(&mut app, KeyCode::Char('D'));
        for _ in 0..steps {
            press(&mut app, KeyCode::Char('l'));
        }
        run_until(&mut app, |action| matches!(action, Action::Notify(_))).await;
        assert_eq!(
            after_the_check(&app),
            (false, Some(checked.to_owned())),
            "{:?}",
            NetworksSubTab::ALL[steps]
        );
        app.process_action(&Action::NetworksSubTab(NetworksSubTab::Networks))
            .expect("back to the networks");
    }

    // Another screen, and the help overlay, are in front.
    for key in [KeyCode::Tab, KeyCode::Char('?')] {
        app.active_screen = ScreenId::Networks;
        select(&mut app, &demo, "Studio");
        press(&mut app, KeyCode::Char('D'));
        press(&mut app, key);
        run_until(&mut app, |action| {
            matches!(action, Action::NetworkDeleteChecked { .. })
        })
        .await;
        // Whatever the check's arrival queued has its say too.
        while let Ok(action) = app.action_rx.try_recv() {
            app.process_action(&action).expect("action");
        }
        assert_eq!(
            after_the_check(&app),
            (false, Some(checked.to_owned())),
            "{key:?}"
        );
        press(&mut app, KeyCode::Esc);
    }

    assert!(
        demo.networks_snapshot()
            .iter()
            .any(|network| network.name == "Studio"),
        "nothing was deleted"
    );
}

/// A save and a delete check that end after a switch to another
/// controller are about a network that is no longer on screen.
#[tokio::test]
async fn an_answer_about_the_previous_controllers_network_is_dropped() {
    for keys in [
        &[KeyCode::Char('D')][..],
        &[KeyCode::Char('e'), KeyCode::Char('x'), KeyCode::Enter],
    ] {
        let (mut app, demo) = networks_app().await;
        select(&mut app, &demo, "Studio");
        for key in keys {
            press(&mut app, *key);
        }
        while let Ok(action) = app.action_rx.try_recv() {
            app.process_action(&action).expect("action");
        }
        app.process_action(&Action::ControllerChanged)
            .expect("change");
        run_until(&mut app, |action| {
            matches!(
                action,
                Action::NetworkDeleteChecked { .. } | Action::Notify(_)
            )
        })
        .await;
        assert!(app.notices.is_empty(), "{keys:?}: {:?}", app.notices);
        assert!(app.asked().is_none(), "{keys:?}");
    }
}

#[test]
fn only_a_controller_that_is_not_connected_refuses_writes() {
    use unifly_api::ConnectionState;

    assert!(state_accepts_writes(&ConnectionState::Connected));
    assert!(
        state_accepts_writes(&ConnectionState::Reconnecting { attempt: 1 }),
        "a failed refresh leaves the command path up"
    );
    for down in [
        ConnectionState::Disconnected,
        ConnectionState::Connecting,
        ConnectionState::Failed,
    ] {
        assert!(!state_accepts_writes(&down), "{down:?}");
    }
}

/// A controller whose periodic refresh is failing reads `Reconnecting`
/// while its clients and command processor are still up. A save and a
/// policy move are still sent there, and answer for themselves.
#[tokio::test]
async fn a_save_and_a_move_are_still_sent_while_a_refresh_is_failing() {
    use unifly_api::ConnectionState;
    use wiremock::matchers::{body_partial_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use crate::tui::app::firewall::tests as fw;

    let server = MockServer::start().await;
    // Nothing a refresh reads is served, so the first one fails.
    let controller = fw::controller_refreshing(&server, 1).await;
    let mut state = controller.connection_state();
    tokio::time::timeout(
        Duration::from_secs(15),
        state.wait_for(|state| matches!(state, ConnectionState::Reconnecting { .. })),
    )
    .await
    .expect("a failed periodic refresh shows in the state")
    .expect("the state channel stays open");

    let id = uuid::Uuid::from_u128(0x4e7);
    let route = format!(
        "/proxy/network/integration/v1/sites/{}/networks/{id}",
        fw::SITE
    );
    let mut stored = json!({
        "id": id, "name": "Lab", "enabled": true, "management": "UNMANAGED",
        "vlanId": 30, "metadata": {"origin": "USER_DEFINED"},
    });
    Mock::given(method("GET"))
        .and(path(route.clone()))
        .respond_with(ResponseTemplate::new(200).set_body_json(&stored))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    stored["name"] = json!("Workshop");
    Mock::given(method("GET"))
        .and(path(route.clone()))
        .respond_with(ResponseTemplate::new(200).set_body_json(&stored))
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path(route))
        .and(body_partial_json(json!({"name": "Workshop"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(stored))
        .expect(1)
        .mount(&server)
        .await;
    fw::mount_ordering_expecting(&server, (&[1, 3, 2], &[4]), 1).await;
    let mut app = App::new(Some(controller.clone()), None, false, true);

    app.process_action(&Action::NetworkSave(
        unifly_api::EntityId::Uuid(id),
        Box::new(unifly_api::UpdateNetworkRequest {
            name: Some("Workshop".into()),
            ..Default::default()
        }),
    ))
    .expect("save handling");
    let saved = run_until(&mut app, |action| {
        matches!(action, Action::NetworkEditResult(_))
    })
    .await;
    assert!(
        matches!(saved.inner(), Action::NetworkEditResult(Ok(()))),
        "{saved:?}"
    );

    app.process_action(&fw::move_down()).expect("move handling");
    let moved = fw::outcome(&mut app).await;
    assert!(
        moved.message.starts_with("Moved policy-2 down"),
        "{}",
        moved.message
    );
    server.verify().await;
    controller.disconnect().await;
}

#[test]
fn references_read_as_counts_per_kind() {
    let references = json!({ "referenceResources": [
        { "resourceType": "CLIENT", "referenceCount": 12 },
        { "resourceType": "WIFI", "referenceCount": 1, "references": [] },
        { "resourceType": "NEXT_AI", "referenceCount": 2 },
    ]});
    assert_eq!(
        reference_summary(&references),
        (
            "In use by 12 clients, 1 WiFi network, 2 other settings. They lose this network. \
             This cannot be undone."
                .to_owned(),
            true
        )
    );
    assert_eq!(
        reference_summary(&json!({ "referenceResources": [] })),
        ("Nothing uses it. This cannot be undone.".to_owned(), false)
    );
    let unused = json!({ "referenceResources": [
        { "resourceType": "CLIENT", "referenceCount": 0 },
    ]});
    assert!(!reference_summary(&unused).1, "a zero count is no use");
}
