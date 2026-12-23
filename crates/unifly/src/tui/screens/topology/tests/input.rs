//! Moving the cursor, the view, and the zoom.

use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use pretty_assertions::assert_eq;

use super::*;
use crate::tui::widgets::click::{click_label, fit_hints, hint_text, mouse};

/// The devices the cursor lands on when `keys` are pressed one by one.
fn walk(screen: &mut TopologyScreen, keys: &str) -> Vec<String> {
    keys.chars()
        .map(|key| {
            press(screen, KeyCode::Char(key));
            selected(screen).to_owned()
        })
        .collect()
}

/// Where the state glyph of the device named `name` is drawn.
fn place(screen: &TopologyScreen, name: &str) -> (u16, u16) {
    let area = screen.area.get();
    let rows = draw(screen, area.width + 2, area.height + 2);
    let at = click_label(&rows, name, name);
    (at.column, at.row)
}

fn release(screen: &mut TopologyScreen, column: u16, row: u16) -> Option<Action> {
    let event = mouse(MouseEventKind::Up(MouseButton::Left), column, row);
    screen.handle_mouse_input(event)
}

fn tap(screen: &mut TopologyScreen, name: &str) -> Option<Action> {
    let (column, row) = place(screen, name);
    let down = mouse(MouseEventKind::Down(MouseButton::Left), column, row);
    assert!(screen.handle_mouse_input(down).is_none(), "acts on release");
    release(screen, column, row)
}

#[test]
fn arrows_move_to_the_device_that_way() {
    let mut screen = at(Level::Compact, "gw", screen_with(harbor()));
    draw(&screen, 100, 40);
    // Down the tree, along a row, and back up to the parent.
    assert_eq!(
        walk(&mut screen, "jjhjkllkk"),
        [
            "core", "ap-dock", "edge", "ap-attic", "edge", "ap-dock", "ap-hall", "core", "gw"
        ]
    );
    // The edge of the map holds the cursor.
    assert_eq!(walk(&mut screen, "k"), ["gw"]);
    // Past the last of a branch is what lies below it.
    screen.select(index_of(&screen, "ap-yard"));
    assert_eq!(walk(&mut screen, "jjk"), ["ap-lost", "ap-lost", "ap-yard"]);
}

#[test]
fn arrows_walk_wrapped_rows_before_leaving_the_family() {
    let mut screen = at(Level::Names, "gw", screen_with(wide(2, 12)));
    draw(&screen, 80, 40);
    // Five names fit a row, so the column under ap-0-00 is 05 and then 10.
    assert_eq!(
        walk(&mut screen, "jjjjj"),
        ["core", "sw-0", "ap-0-00", "ap-0-05", "ap-0-10"]
    );
    assert_eq!(walk(&mut screen, "jj"), ["sw-1", "ap-1-00"]);
    assert_eq!(
        walk(&mut screen, "ljkk"),
        ["ap-1-01", "ap-1-06", "ap-1-01", "sw-1"]
    );
}

#[test]
fn every_device_can_be_reached_with_the_arrows() {
    for devices in [harbor(), wide(4, 15), deep(20)] {
        for level in [Level::Names, Level::Cards] {
            let mut screen = at(level, "gw", screen_with(devices.clone()));
            draw(&screen, 80, 22);
            let start = screen.selected_index().expect("the gateway");
            let mut reached = std::collections::HashSet::from([start]);
            let mut waiting = vec![start];
            while let Some(from) = waiting.pop() {
                for key in ['h', 'j', 'k', 'l'] {
                    screen.select(from);
                    press(&mut screen, KeyCode::Char(key));
                    let to = screen.selected_index().expect("the cursor stays");
                    if reached.insert(to) {
                        waiting.push(to);
                    }
                }
            }
            assert_eq!(reached.len(), devices.len(), "{}", level.label());
        }
    }
}

#[test]
fn the_cursor_is_always_brought_into_view() {
    for level in [Level::Names, Level::Compact, Level::CloseUp] {
        let mut screen = at(level, "", screen_with(wide(4, 15)));
        draw(&screen, 80, 22);
        for _ in 0..screen.site.devices.len() {
            press(&mut screen, KeyCode::Char(']'));
            let index = screen.selected_index().expect("a cursor");
            let scene = screen.last_scene();
            assert!(
                scene.shows(index),
                "{} at {}",
                selected(&screen),
                level.label()
            );
        }
        // The walk goes around.
        assert_eq!(
            walk(&mut screen, "][Gg"),
            ["gw", "ap-3-14", "ap-3-14", "gw"]
        );
    }
}

#[test]
fn the_first_key_places_the_cursor_on_screen() {
    let mut screen = at(Level::CloseUp, "", screen_with(wide(4, 15)));
    draw(&screen, 80, 22);
    press(&mut screen, KeyCode::PageDown);
    press_all(&mut screen, "JJJJJJJJJJ");
    assert!(matches!(
        press(&mut screen, KeyCode::Enter),
        Some(Action::Invalidate)
    ));
    let index = screen.selected_index().expect("a cursor");
    assert!(screen.last_scene().shows(index));
    assert_ne!(selected(&screen), "gw", "the gateway is off screen");
}

#[test]
fn enter_opens_the_device_under_the_cursor() {
    let mut screen = screen_with(harbor());
    draw(&screen, 100, 40);
    press(&mut screen, KeyCode::Enter);
    assert_eq!(selected(&screen), "gw");
    let Some(Action::ShowDevice(id)) = press(&mut screen, KeyCode::Enter) else {
        panic!("Enter opens the device");
    };
    assert_eq!(id.to_string(), "device-1");
}

#[test]
fn trouble_is_one_key_away() {
    let mut screen = screen_with(harbor());
    draw(&screen, 100, 40);
    assert_eq!(walk(&mut screen, "!!!"), ["ap-dock", "ap-attic", "ap-dock"]);

    let mut calm = screen_with(wide(1, 2));
    draw(&calm, 100, 40);
    assert_eq!(walk(&mut calm, "!"), ["nothing"]);
    assert!(!hint_text(&calm.status_hints()).contains('!'));
}

#[test]
fn escape_steps_back_one_thing_at_a_time() {
    let mut screen = at(Level::Compact, "core", screen_with(harbor()));
    draw(&screen, 100, 40);
    press_all(&mut screen, "c");
    screen.apply_action(&Action::SearchInput("ap-".into()));

    let esc = press(&mut screen, KeyCode::Esc);
    assert!(matches!(esc, Some(Action::CloseSearch)), "{esc:?}");
    screen.apply_action(&Action::CloseSearch);
    assert!(screen.lists_clients());
    assert!(press(&mut screen, KeyCode::Esc).is_some());
    assert!(!screen.lists_clients());
    assert!(press(&mut screen, KeyCode::Esc).is_some());
    assert_eq!(selected(&screen), "nothing");
    // Nothing left to close: the key is the App's.
    assert!(press(&mut screen, KeyCode::Esc).is_none());
}

#[test]
fn zoom_steps_through_the_levels_and_f_goes_back_to_fit() {
    let mut screen = screen_with(harbor());
    let level = |screen: &TopologyScreen| screen.last_scene().map.level;
    draw(&screen, 90, 30);
    assert_eq!(level(&screen), Level::Compact);

    press_all(&mut screen, "+");
    assert_eq!(level(&screen), Level::Cards);
    press_all(&mut screen, "++");
    assert_eq!(level(&screen), Level::CloseUp);
    press_all(&mut screen, "-----");
    assert_eq!(level(&screen), Level::Names);
    // A level that was asked for stays when the terminal changes size.
    draw(&screen, 183, 54);
    assert_eq!(level(&screen), Level::Names);
    press_all(&mut screen, "f");
    assert_eq!(level(&screen), Level::CloseUp);
}

#[test]
fn zoom_holds_the_cursor_where_it_is() {
    let mut screen = at(Level::Compact, "ap-1-08", screen_with(wide(4, 15)));
    draw(&screen, 80, 30);
    press_all(&mut screen, "J");
    for key in ["+", "+", "-", "-"] {
        let before = place(&screen, "ap-1-08").1;
        press_all(&mut screen, key);
        let after = place(&screen, "ap-1-08").1;
        assert!(
            before.abs_diff(after) <= 3,
            "{key}: row {before} to {after}"
        );
        assert_eq!(selected(&screen), "ap-1-08");
    }
}

#[test]
fn control_and_the_wheel_zoom_on_the_pointer() {
    let mut screen = at(Level::Compact, "", screen_with(wide(4, 15)));
    draw(&screen, 80, 30);
    press_all(&mut screen, "JJJJ");
    let before = place(&screen, "ap-0-08");
    let wheel = MouseEvent {
        modifiers: KeyModifiers::CONTROL,
        ..mouse(MouseEventKind::ScrollUp, before.0, before.1)
    };
    screen.handle_mouse_input(wheel);
    assert_eq!(screen.last_scene().map.level, Level::Cards);
    let after = place(&screen, "ap-0-08");
    assert!(before.1.abs_diff(after.1) <= 2, "{before:?} to {after:?}");
}

#[test]
fn the_map_cannot_be_panned_out_of_sight() {
    let mut screen = at(Level::Compact, "", screen_with(wide(4, 15)));
    for (key, name) in [('J', "ap-3-14"), ('K', "gw")] {
        draw(&screen, 80, 30);
        press_all(&mut screen, &key.to_string().repeat(200));
        let map = drawing(&screen, 80, 30);
        assert!(map.contains(name), "{key}:\n{map}");
    }
    // One key back moves it at once, however long the other was held.
    press_all(&mut screen, &"K".repeat(50));
    let origin = screen.last_scene().origin;
    press_all(&mut screen, "J");
    assert_eq!(screen.last_scene().origin.1, origin.1 + 3);
}

#[test]
fn a_drag_moves_the_map_with_the_pointer_and_selects_nothing() {
    let mut screen = at(Level::Compact, "", screen_with(wide(4, 15)));
    draw(&screen, 80, 30);
    press_all(&mut screen, "JJJJ");
    let (column, row) = place(&screen, "ap-0-08");
    screen.handle_mouse_input(mouse(MouseEventKind::Down(MouseButton::Left), column, row));
    screen.handle_mouse_input(mouse(
        MouseEventKind::Drag(MouseButton::Left),
        column,
        row - 4,
    ));
    assert_eq!(place(&screen, "ap-0-08"), (column, row - 4));
    assert!(release(&mut screen, column, row - 4).is_none());
    assert_eq!(selected(&screen), "nothing");
}

#[test]
fn a_tap_selects_a_device_and_a_second_tap_opens_it() {
    let mut screen = at(Level::Cards, "", screen_with(harbor()));
    draw(&screen, 120, 50);
    assert!(matches!(
        tap(&mut screen, "ap-hall"),
        Some(Action::Invalidate)
    ));
    assert_eq!(selected(&screen), "ap-hall");
    assert!(matches!(
        tap(&mut screen, "ap-hall"),
        Some(Action::ShowDevice(_))
    ));
}

#[test]
fn a_refresh_during_a_tap_cannot_change_what_it_lands_on() {
    let refresh = |screen: &mut TopologyScreen, devices: Vec<Arc<Device>>| {
        screen.apply_action(&Action::DevicesUpdated(Arc::new(devices)));
    };
    let down = |(column, row)| mouse(MouseEventKind::Down(MouseButton::Left), column, row);

    // The device under the finger leaves the site before it lifts.
    let mut screen = at(Level::Compact, "core", screen_with(harbor()));
    let (column, row) = place(&screen, "edge");
    screen.handle_mouse_input(down((column, row)));
    let mut devices = harbor();
    devices.retain(|device| device.name.as_deref() != Some("edge"));
    refresh(&mut screen, devices);
    let action = release(&mut screen, column, row);
    assert!(action.is_none(), "{action:?}");
    assert_eq!(selected(&screen), "core");

    // The list comes back in another order, before the press and again
    // before the release, with no frame drawn in between.
    let mut screen = at(Level::Compact, "core", screen_with(harbor()));
    let (column, row) = place(&screen, "ap-hall");
    refresh(&mut screen, harbor().into_iter().rev().collect());
    screen.handle_mouse_input(down((column, row)));
    refresh(&mut screen, harbor());
    release(&mut screen, column, row);
    assert_eq!(selected(&screen), "ap-hall");
}

#[test]
fn a_cursor_whose_device_leaves_the_site_goes_with_it() {
    let mut screen = at(Level::Compact, "ap-hall", screen_with(harbor()));
    let mut devices = harbor();
    screen.apply_action(&Action::DevicesUpdated(Arc::new(devices.clone())));
    assert_eq!(selected(&screen), "ap-hall");
    devices.retain(|device| device.name.as_deref() != Some("ap-hall"));
    screen.apply_action(&Action::DevicesUpdated(Arc::new(devices)));
    assert!(screen.selected.is_none());
}

#[test]
fn another_controller_starts_from_a_clean_map() {
    let mut screen = at(Level::Names, "ap-hall", screen_with(harbor()));
    screen.set_focused(true);
    press_all(&mut screen, "c");
    screen.apply_action(&Action::SearchInput("ap".into()));
    screen.apply_action(&Action::ControllerChanged);
    assert!(screen.site.devices.is_empty() && screen.selected.is_none());
    assert!(screen.level.is_none() && screen.query.is_empty());
    assert_eq!(screen.clients, ClientList::Closed);
    assert!(screen.focused());
}

#[test]
fn search_goes_to_a_device_and_brackets_walk_the_matches() {
    let mut screen = at(Level::Compact, "", screen_with(harbor()));
    draw(&screen, 100, 40);
    screen.apply_action(&Action::SearchInput("AP-".into()));
    assert_eq!(selected(&screen), "ap-dock");
    let title = draw(&screen, 100, 40)[0].clone();
    assert!(title.contains("\"AP-\" 5 matches"), "{title}");
    assert!(hint_text(&screen.status_hints()).contains("] next match"));
    assert_eq!(
        walk(&mut screen, "]]]]]"),
        ["ap-hall", "ap-attic", "ap-yard", "ap-lost", "ap-dock"]
    );

    // An address finds its device, and a query for nothing says so.
    screen.apply_action(&Action::SearchInput("10.40.0.4".into()));
    assert_eq!(selected(&screen), "ap-hall");
    screen.apply_action(&Action::SearchInput("printer".into()));
    let title = draw(&screen, 100, 40)[0].clone();
    assert!(title.contains("no match"), "{title}");
    assert_eq!(selected(&screen), "ap-hall", "the cursor stays");
}

#[test]
fn searching_for_a_client_goes_to_the_device_it_is_on() {
    let clients = (1..=100)
        .map(|index| wired(index, &format!("desk-{index:03}"), 3))
        .chain([wired(101, "printer", 3)])
        .collect();
    let mut screen = with_clients(at(Level::Compact, "", screen_with(harbor())), clients);
    draw(&screen, 80, 40);
    screen.apply_action(&Action::SearchInput("print".into()));
    assert_eq!(selected(&screen), "edge");
    let text = draw(&screen, 80, 40).join("\n");
    assert!(text.contains("client on 1 device"), "{text}");
    // The list opens by itself with the client in it, ahead of the rest.
    assert!(text.contains("printer"), "{text}");
    assert!(text.contains("more"), "{text}");

    screen.apply_action(&Action::CloseSearch);
    assert!(!draw(&screen, 80, 40).join("\n").contains("printer"));
}

#[test]
fn a_mac_finds_its_device_or_the_one_its_client_is_on() {
    let clients = vec![wired(9, "printer", 3)];
    let mut screen = with_clients(at(Level::Compact, "", screen_with(harbor())), clients);
    draw(&screen, 100, 40);
    screen.apply_action(&Action::SearchInput(mac(4).to_uppercase()));
    assert_eq!(selected(&screen), "ap-hall");
    let title = draw(&screen, 100, 40)[0].clone();
    assert!(title.contains("1 match"), "{title}");

    screen.apply_action(&Action::SearchInput("82:8b:02:66:7c:09".into()));
    assert_eq!(selected(&screen), "edge");
    let text = draw(&screen, 100, 40).join("\n");
    assert!(text.contains("client on 1 device"), "{text}");
    assert!(text.contains("printer"), "{text}");

    // Two letters of a name are not a piece of every address.
    screen.apply_action(&Action::SearchInput("ee".into()));
    let title = draw(&screen, 100, 40)[0].clone();
    assert!(title.contains("no match"), "{title}");
}

#[test]
fn the_client_list_a_search_opened_closes_with_its_key() {
    let clients = vec![wired(9, "printer", 3), wired(10, "desk", 3)];
    let mut screen = with_clients(at(Level::Compact, "", screen_with(harbor())), clients);
    let listed = |screen: &TopologyScreen| draw(screen, 100, 40).join("\n").contains("desk");
    let label = |screen: &TopologyScreen| {
        let hints = hint_text(&screen.status_hints());
        if hints.contains("c hide clients") {
            "hide"
        } else {
            "show"
        }
    };
    draw(&screen, 100, 40);

    screen.apply_action(&Action::SearchInput("print".into()));
    for (key, shown) in [("", true), ("c", false), ("c", true), ("c", false)] {
        press_all(&mut screen, key);
        assert_eq!(listed(&screen), shown, "after {key:?}");
        assert_eq!(label(&screen), if shown { "hide" } else { "show" });
    }

    // A search that finds nothing has no client to show.
    screen.apply_action(&Action::SearchInput("printers".into()));
    assert!(!listed(&screen));
    // A list opened by hand is not the search's to close.
    press_all(&mut screen, "c");
    screen.apply_action(&Action::SearchInput("print".into()));
    screen.apply_action(&Action::CloseSearch);
    assert!(listed(&screen));
}

#[test]
fn the_status_bar_offers_what_works_right_now() {
    assert!(TopologyScreen::new().status_hints().is_empty());

    let mut screen = screen_with(harbor());
    draw(&screen, 90, 30);
    assert_eq!(
        hint_text(&screen.status_hints()),
        "Enter select  c clients  + zoom in  - zoom out  ! next problem"
    );
    press_all(&mut screen, "]c++");
    assert_eq!(
        hint_text(&screen.status_hints()),
        "Enter open  c hide clients  - zoom out  f fit  ! next problem"
    );
    let narrow = fit_hints(screen.status_hints(), 28);
    let narrow: Vec<_> = narrow.into_iter().map(|hint| (0, hint)).collect();
    assert_eq!(hint_text(&narrow), "Enter open  c hide clients");
}

#[test]
fn help_fits_its_columns() {
    for (keys, description) in TopologyScreen::new().help() {
        assert!(keys.chars().count() <= 12, "{keys}");
        assert!(description.chars().count() <= 24, "{description}");
    }
}
