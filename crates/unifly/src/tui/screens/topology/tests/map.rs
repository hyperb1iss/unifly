//! What the map draws and where.

use std::collections::HashSet;

use pretty_assertions::assert_eq;

use super::super::face::fit_cells;
use super::super::layout::lay_out;
use super::super::pen::joint;
use super::super::site::LinkKind;
use super::*;

const EVERY_LEVEL: [Level; 4] = Level::CLOSEST_FIRST;

/// The parent `name` hangs under, and how it is linked.
fn uplink<'a>(screen: &'a TopologyScreen, name: &str) -> Option<(&'a str, LinkKind)> {
    let (parent, kind) = screen.site.uplink(index_of(screen, name))?;
    Some((screen.site.devices[parent].name.as_deref()?, kind))
}

#[test]
fn links_follow_the_uplinks_the_controller_reports() {
    let screen = screen_with(harbor());
    assert_eq!(uplink(&screen, "gw"), None);
    assert_eq!(uplink(&screen, "core"), Some(("gw", LinkKind::Wired)));
    assert_eq!(uplink(&screen, "ap-attic"), Some(("edge", LinkKind::Wired)));
    // Only a reported wireless medium makes a mesh link: the two access
    // points on a switch are plain ones.
    assert_eq!(uplink(&screen, "ap-hall"), Some(("core", LinkKind::Wired)));
    assert_eq!(
        uplink(&screen, "ap-yard"),
        Some(("ap-hall", LinkKind::Mesh))
    );
    // Nothing says where this one hangs, so it is not put under the gateway.
    assert_eq!(uplink(&screen, "ap-lost"), None);
}

#[test]
fn an_uplink_given_by_id_is_followed_too() {
    let by_id = json!({ "uplink_device_mac": null, "uplink_device_id": "device-1" });
    let screen = screen_with(vec![
        node(1, "gw", GATEWAY, None, &json!({})),
        node(2, "core", SWITCH, None, &by_id),
    ]);
    assert_eq!(uplink(&screen, "core"), Some(("gw", LinkKind::Wired)));
}

#[test]
fn uplinks_that_form_a_loop_still_draw_every_device() {
    let screen = screen_with(vec![
        node(1, "sw-a", SWITCH, Some(3), &json!({})),
        node(2, "sw-b", SWITCH, Some(1), &json!({})),
        node(3, "sw-c", SWITCH, Some(2), &json!({})),
        node(4, "sw-self", SWITCH, Some(4), &json!({})),
    ]);
    let map = drawing(&screen, 100, 40);
    for name in ["sw-a", "sw-b", "sw-c", "sw-self"] {
        assert_eq!(map.matches(name).count(), 1, "{name}:\n{map}");
    }
}

#[test]
fn siblings_share_one_run_with_a_junction_for_each() {
    let screen = at(Level::Compact, "", screen_with(harbor()));
    let expected = "                 ╭────────────╮
                 │ ● gw   142 │
                 ╰──────┬─────╯
                        │
                 port 2 │
                 ╭──────┴─────╮
                 │ ● core   2 │
                 ╰──────┬─────╯
       ╭────────────────┼─────────────────╮
port 3 │ 2.5G    port 5 │ offline  port 4 │ 2.5G
╭──────┴─────╮  ╭───────┴──────╮  ╭───────┴──────╮
│ ● edge   3 │  │ ○ ap-dock    │  │ ● ap-hall  4 │
╰──────┬─────╯  ╰──────────────╯  ╰───────┬──────╯
       │                                  ╎
port 8 │ updating                         ╎ mesh
╭──────┴─────╮                    ╭───────┴──────╮
│ ◐ ap-attic │                    │ ● ap-yard  6 │
╰────────────╯                    ╰──────────────╯

┈┈ uplink unknown ┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈
                 ╭──────────────╮
                 │ ● ap-lost  7 │
                 ╰──────────────╯";
    assert_eq!(drawing(&screen, 100, 40), expected);
}

#[test]
fn siblings_too_many_for_a_row_wrap_off_a_lane() {
    let screen = at(Level::Compact, "", screen_with(harbor()));
    let map = drawing(&screen, 50, 60);
    let core = "            │ ● core   2 │
            ╰──────┬─────╯
╭─────────┬────────┴────────╮
│  port 3 │ 2.5G     port 5 │ offline
│ ╭───────┴──────╮  ╭───────┴──────╮
│ │ ● edge     3 │  │ ○ ap-dock    │
│ ╰───────┬──────╯  ╰──────────────╯
│         │
│  port 8 │ updating
│  ╭──────┴─────╮
│  │ ◐ ap-attic │
│  ╰────────────╯
╰─────────╮
   port 4 │ 2.5G
  ╭───────┴──────╮
  │ ● ap-hall  4 │
  ╰───────┬──────╯";
    assert!(map.contains(core), "{map}");
}

#[test]
fn the_way_from_the_cursor_to_the_gateway_is_heavy() {
    let screen = at(Level::Names, "ap-yard", screen_with(harbor()));
    let expected = "● gw 142
┃
● core 2
┡━━━━━━━━━━━━━━━━━━━━┯━━━━━━━━━━━━━━━━━━┓
● edge 3             ○ ap-dock offline  ● ap-hall 4
│                                       ╏
◐ ap-attic updating                     ● ap-yard 6 mesh";
    let map = drawing(&screen, 100, 40);
    assert!(map.starts_with(expected), "{map}");

    let screen = at(Level::Compact, "ap-hall", screen_with(harbor()));
    let path = "                 ╰──────┰─────╯
       ╭────────────────╄━━━━━━━━━━━━━━━━━┓
port 3 │ 2.5G    port 5 │ offline  port 4 ┃ 2.5G
╭──────┴─────╮  ╭───────┴──────╮  ┏━━━━━━━┻━━━━━━┓
│ ● edge   3 │  │ ○ ap-dock    │  ┃ ● ap-hall  4 ┃
╰──────┬─────╯  ╰──────────────╯  ┗━━━━━━━┯━━━━━━┛";
    let map = drawing(&screen, 100, 40);
    assert!(map.contains(path), "{map}");
}

#[test]
fn every_way_lines_can_meet_has_its_own_character() {
    let mut drawn = HashSet::new();
    for arms in 0..81u8 {
        drawn.insert(joint(
            [arms % 3, arms / 3 % 3, arms / 9 % 3, arms / 27],
            false,
        ));
    }
    assert_eq!(drawn.len(), 81);
}

/// Every level of every shape, laid out at several widths.
fn each_layout(check: impl Fn(&TopologyScreen, &super::super::layout::Map, &str)) {
    let strays = (0..60)
        .map(|index| {
            let name = format!("ap-{index}");
            node(index, &name, ACCESS_POINT, None, &json!({}))
        })
        .collect();
    for (shape, devices) in [
        ("harbor", harbor()),
        ("wide", wide(4, 15)),
        ("flat", wide(1, 70)),
        ("deep", deep(32)),
        ("strays", strays),
    ] {
        let screen = screen_with(devices);
        for level in EVERY_LEVEL {
            for columns in [76, 116, 181] {
                let map = lay_out(&screen.site, level, columns);
                let what = format!("{shape} at {} in {columns}", level.label());
                check(&screen, &map, &what);
            }
        }
    }
}

#[test]
fn no_two_devices_overlap_or_touch() {
    each_layout(|_, map, what| {
        for (index, node) in map.nodes.iter().enumerate() {
            assert!(node.x >= 0 && node.right() <= map.width, "{what}");
            assert!(node.y >= 0 && node.bottom() <= map.height, "{what}");
            for other in &map.nodes[index + 1..] {
                let apart = node.right() < other.x
                    || other.right() < node.x
                    || node.bottom() <= other.y
                    || other.bottom() <= node.y;
                assert!(apart, "{what}: device {index} overlaps another");
            }
        }
    });
}

#[test]
fn no_link_crosses_a_device() {
    each_layout(|_, map, what| {
        for wire in &map.wires {
            let ends = [wire.parent, wire.child];
            for run in wire.points.windows(2) {
                let ((ax, ay), (bx, by)) = (run[0], run[1]);
                for (index, node) in map.nodes.iter().enumerate() {
                    let across = node.x <= ax.max(bx) && ax.min(bx) < node.right();
                    let down = node.y <= ay.max(by) && ay.min(by) < node.bottom();
                    assert!(
                        ends.contains(&index) || !(across && down),
                        "{what}: the link into {} runs through {index}",
                        wire.child
                    );
                }
            }
        }
    });
}

#[test]
fn large_sites_scroll_one_way_only() {
    for devices in [wide(4, 15), wide(1, 70)] {
        let screen = screen_with(devices);
        for level in EVERY_LEVEL {
            for columns in [76, 116, 181] {
                let map = lay_out(&screen.site, level, columns);
                assert!(map.width <= columns, "{} in {columns}", level.label());
            }
        }
    }
    // Where the levels nest too deep for that, bare names still fit.
    let map = lay_out(&screen_with(deep(32)).site, Level::Names, 76);
    assert!(map.width <= 76, "{}", map.width);
}

#[test]
fn the_map_opens_at_the_closest_level_that_shows_it_whole() {
    let screen = screen_with(harbor());
    for (width, height, level) in [
        (183, 54, Level::CloseUp),
        (120, 40, Level::Cards),
        (90, 30, Level::Compact),
        (78, 20, Level::Names),
    ] {
        let title = &draw(&screen, width, height)[0];
        let expected = format!("Topology (8)  \u{00B7}  {}, fit \u{2500}", level.label());
        assert!(title.contains(&expected), "{width}x{height}: {title}");
    }
}

#[test]
fn a_map_too_big_for_any_level_says_how_much_is_out_of_view() {
    let mut screen = screen_with(wide(4, 15));
    let title = draw(&screen, 80, 22)[0].clone();
    assert!(
        title.contains("names, fit  \u{00B7}  more \u{2193}"),
        "{title}"
    );
    assert!(!title.contains('\u{2191}'), "nothing is above: {title}");

    press(&mut screen, KeyCode::Char('G'));
    let title = draw(&screen, 80, 22)[0].clone();
    assert!(title.contains("more \u{2191}"), "{title}");
    assert!(!title.contains('\u{2193}'), "nothing is below: {title}");
}

#[test]
fn an_unknown_count_is_never_drawn_as_zero() {
    let unknown = json!({ "client_count": null, "model": null, "ip": null });
    let devices = || {
        vec![
            node(1, "gw", GATEWAY, None, &unknown),
            node(2, "core", SWITCH, Some(1), &json!({ "client_count": 0 })),
        ]
    };
    let map = drawing(&at(Level::Names, "", screen_with(devices())), 60, 20);
    assert_eq!(map, "\u{25CF} gw\n\u{2502}\n\u{25CF} core 0");

    let screen = at(Level::CloseUp, "", screen_with(devices()));
    let gateway: Vec<String> = drawing(&screen, 60, 30)
        .lines()
        .skip(1)
        .take(6)
        .map(|row| row.trim().trim_matches('\u{2502}').trim().to_owned())
        .collect();
    let dash = "\u{2500}";
    assert_eq!(gateway, ["\u{25CF} gw", "gateway", dash, dash, dash, dash]);
}

#[test]
fn what_is_wrong_is_spelled_out_at_every_level() {
    let mut devices = harbor();
    devices.push(node(
        9,
        "ap-new",
        ACCESS_POINT,
        None,
        &json!({ "state": "PendingAdoption" }),
    ));
    for level in EVERY_LEVEL {
        let map = drawing(&at(level, "", screen_with(devices.clone())), 120, 60);
        for word in [
            "offline",
            "updating",
            "not adopted",
            "uplink unknown",
            "mesh",
        ] {
            assert_eq!(map.matches(word).count(), 1, "{word}:\n{map}");
        }
    }
}

#[test]
fn wide_characters_are_measured_in_cells() {
    let name = "\u{4F1A}\u{8B70}\u{5BA4}";
    let mut devices = harbor();
    devices.push(node(9, name, ACCESS_POINT, Some(2), &json!({})));
    let screen = at(Level::Compact, "", screen_with(devices));
    let map = drawing(&screen, 120, 40);
    // The test buffer reads a wide character's second cell as a blank.
    let row = map
        .lines()
        .find(|row| row.contains('\u{5BA4}'))
        .expect("the name");
    assert!(row.contains("\u{5BA4}  "), "{map}");
    assert!(row.trim_end().ends_with('\u{2502}'), "{map}");

    assert_eq!(fit_cells(name, 6), name);
    assert_eq!(fit_cells(name, 5), "\u{4F1A}\u{8B70}\u{2026}");
    assert_eq!(fit_cells(name, 4), "\u{4F1A}\u{2026}");
}

#[tokio::test]
async fn the_demo_fleet_shows_every_device_at_common_sizes() {
    let demo = unifly_api::Controller::demo(unifly_api::DemoFleetOptions::default());
    demo.connect().await.expect("demo fleet connects");
    let devices = demo.devices_snapshot();
    demo.disconnect().await;

    let screen = screen_with(devices.to_vec());
    // The screen's area on 80x24, 100x30, and 120x34 terminals.
    for (width, height) in [(80, 22), (100, 28), (120, 32)] {
        let rows = draw(&screen, width, height);
        assert!(!rows[0].contains("more"), "{}", rows[0]);
        let text = rows.join("\n");
        for device in devices.iter() {
            let name = device.name.as_deref().expect("a named device");
            assert!(text.contains(name), "{name} at {width}x{height}:\n{text}");
        }
    }
}

#[test]
fn the_map_follows_a_refresh() {
    let bare = json!({ "client_count": null });
    let site = |ap: &str| {
        vec![
            node(1, "gw", GATEWAY, None, &bare),
            node(2, ap, ACCESS_POINT, Some(1), &bare),
        ]
    };
    let mut screen = at(Level::Cards, "", screen_with(site("ap")));
    assert!(!drawing(&screen, 100, 30).contains("client"));

    let clients = vec![wired(1, "nas", 2), wired(2, "desk", 2)];
    screen = with_clients(screen, clients);
    assert!(drawing(&screen, 100, 30).contains("2 clients"));

    // A longer name takes a wider box, which the same map had no room for.
    let name = "ap-over-the-harbor";
    screen.apply_action(&Action::DevicesUpdated(Arc::new(site(name))));
    let map = drawing(&screen, 100, 30);
    let row = map.lines().find(|row| row.contains(name));
    assert!(
        row.is_some_and(|row| row.trim_end().ends_with('\u{2502}')),
        "{map}"
    );
}

#[test]
fn an_empty_map_says_why_it_is_empty() {
    let mut screen = TopologyScreen::new();
    assert!(draw(&screen, 80, 20).join("\n").contains("Connecting"));

    screen.apply_action(&Action::Connected);
    let text = draw(&screen, 80, 20).join("\n");
    assert!(text.contains("No devices on this site yet"), "{text}");

    screen.apply_action(&Action::Disconnected("gone".into()));
    assert!(draw(&screen, 80, 20).join("\n").contains("Not connected"));
}

#[test]
fn nothing_panics_at_any_size() {
    // Wide characters, combining marks, and joined emoji.
    let names = [
        "\u{4F1A}\u{8B70}\u{5BA4}\u{306E}\u{7121}\u{7DDA}\u{5C40}\u{4E8C}\u{53F7}\u{6A5F}\u{5317}",
        "cafe\u{301} \u{5D0}\u{5B8}\u{5D1}\u{5BC}\u{5D0} terrasse au fond du jardin",
        "\u{1F469}\u{200D}\u{1F4BB} desk",
    ];
    let odd: Vec<_> = harbor()
        .into_iter()
        .zip(names.iter().cycle())
        .map(|(device, name)| {
            let mut device = Arc::unwrap_or_clone(device);
            device.name = Some((*name).to_owned());
            Arc::new(device)
        })
        .collect();
    let clients = |names: &[&str]| -> Vec<_> {
        let pairs = names.iter().cycle().zip(1..=40);
        pairs
            .map(|(name, at)| wired(at, name, 1 + at % 4))
            .collect()
    };
    let keys = "jlhk]G[g!HJKL+++c-c---f";
    let keys: Vec<KeyCode> = [KeyCode::Enter, KeyCode::PageDown, KeyCode::Right]
        .into_iter()
        .chain(keys.chars().map(KeyCode::Char))
        .collect();
    let mut searched = with_clients(screen_with(harbor()), clients(&["nas", "printer"]));
    searched.apply_action(&Action::SearchInput("e".into()));
    for mut screen in [
        TopologyScreen::new(),
        searched,
        with_clients(screen_with(odd), clients(&names)),
    ] {
        press_at_every_size(&mut screen, &keys);
    }
}
