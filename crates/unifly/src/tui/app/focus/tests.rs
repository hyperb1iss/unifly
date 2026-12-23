use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::tui::app::Target;
use crate::tui::screens::devices::fixtures;
use crate::tui::table::render_lines;
use crate::tui::widgets::click::click_label;
use crossterm::event::{KeyModifiers, MouseEvent};

fn frame(app: &mut App, width: u16, height: u16) -> Vec<String> {
    render_lines(width, height, |frame, _| app.render(frame))
}

fn key(app: &mut App, code: KeyCode) -> Option<Action> {
    app.handle_key_event(KeyEvent::new(code, KeyModifiers::NONE))
        .expect("key")
}

fn drain(app: &mut App) {
    while let Ok(queued) = app.action_rx.try_recv() {
        app.process_action(&queued).expect("queued action");
    }
}

fn press(app: &mut App, code: KeyCode) {
    if let Some(action) = key(app, code) {
        app.process_action(&action).expect("action");
    }
    drain(app);
}

fn clients_app() -> App {
    let mut app = App::new(None, None, false, true);
    app.process_action(&Action::ClientsUpdated(Arc::new(vec![
        fixtures::client(7, "printer-ops", &json!({})),
        fixtures::client(8, "studio-lamp", &json!({})),
    ])))
    .expect("update");
    app.active_screen = ScreenId::Clients;
    app
}

fn ask(app: &mut App, detail: &str) {
    app.process_action(&Action::ShowConfirm(
        ConfirmRequest::new("Delete network Studio?", Action::Quit).detail(detail),
    ))
    .expect("ask");
}

#[test]
fn a_question_nobody_has_seen_is_not_answered() {
    let mut app = clients_app();
    frame(&mut app, 120, 30);
    ask(&mut app, "");
    press(&mut app, KeyCode::Char('y'));
    assert!(app.running, "yes to a question that was never drawn");
    assert!(app.asked().is_some());
}

#[test]
fn a_held_key_never_says_yes() {
    let mut app = clients_app();
    press(&mut app, KeyCode::Char('y'));
    ask(&mut app, "");
    frame(&mut app, 120, 30);
    press(&mut app, KeyCode::Char('y'));
    assert!(app.running, "the copy key was still down");
    assert!(app.asked().is_some());

    // The key is let go of and another pressed: the next one is meant.
    press(&mut app, KeyCode::Char('x'));
    press(&mut app, KeyCode::Char('y'));
    assert!(!app.running);
}

/// Most terminals send a held key as presses with nothing to tell them
/// from new ones but their timing.
#[test]
fn a_repeat_is_told_from_a_new_press_by_its_timing() {
    let start = Instant::now();
    let y = KeyEvent::from(KeyCode::Char('y'));
    let presses = |times: &[u64]| -> Vec<bool> {
        let mut run = KeyRun::default();
        times
            .iter()
            .map(|at| run.press(y, start + Duration::from_millis(*at)))
            .collect()
    };
    // Held: a wait, then a repeat every 30 ms.
    assert_eq!(presses(&[0, 660, 690, 720]), [false, true, true, true]);
    // Pressed again within the wait it cannot be told apart, but a third
    // press can.
    assert_eq!(presses(&[0, 900, 1_800]), [false, true, false]);
    assert_eq!(presses(&[0, 2_500]), [false, false]);

    let mut run = KeyRun::default();
    assert!(!run.press(KeyCode::Char('n').into(), start));
    assert!(!run.press(y, start), "another key");
    let mut repeat = y;
    repeat.kind = KeyEventKind::Repeat;
    let later = start + Duration::from_secs(9);
    assert!(run.press(repeat, later), "a terminal that says so");
}

#[test]
fn a_no_waits_for_the_question_too_and_a_prompt_for_its_field() {
    let mut app = clients_app();
    frame(&mut app, 120, 30);
    ask(&mut app, "");
    press(&mut app, KeyCode::Esc);
    assert!(app.asked().is_some(), "dismissed before it was seen");
    frame(&mut app, 120, 30);
    press(&mut app, KeyCode::Esc);
    assert!(app.asked().is_none());

    // The address it starts from has not been read yet, so Enter does not
    // send it. What is typed ahead is kept, since it will be.
    let prompt = PromptRequest {
        title: "Fixed IP".into(),
        initial: "10.40.20.".into(),
        ..PromptRequest::default()
    };
    app.process_action(&Action::OpenPrompt(prompt))
        .expect("prompt");
    assert!(key(&mut app, KeyCode::Enter).is_none());
    assert!(key(&mut app, KeyCode::Char('5')).is_none());
    // Four rows have no room for the field.
    frame(&mut app, 80, 4);
    assert!(key(&mut app, KeyCode::Enter).is_none());
    assert!(frame(&mut app, 80, 5).join("\n").contains("10.40.20.5"));
    let sent = key(&mut app, KeyCode::Enter);
    assert!(
        matches!(sent, Some(Action::PromptSubmitted(ref text)) if text == "10.40.20.5"),
        "{sent:?}"
    );
}

#[test]
fn a_tap_on_the_last_frame_does_not_open_the_palette_over_a_question() {
    let mut app = clients_app();
    let rows = frame(&mut app, 120, 30);
    ask(&mut app, "");
    let tap = click_label(&rows, "^k jump", "jump");
    if let Some(action) = app.handle_mouse_event(tap).expect("tap") {
        app.process_action(&action).expect("action");
    }
    assert!(app.asked().is_some());
}

#[test]
fn yes_waits_until_the_whole_question_was_readable() {
    let words: Vec<String> = (0..90).map(|n| format!("word{n:02}")).collect();
    for (width, height) in [(80, 24), (80, 12), (80, 7), (40, 9)] {
        let mut app = clients_app();
        ask(&mut app, &words.join(" "));
        let mut seen = String::new();
        for _ in 0..200 {
            seen.push_str(&frame(&mut app, width, height).join("\n"));
            press(&mut app, KeyCode::Char('y'));
            if !app.running {
                break;
            }
            press(&mut app, KeyCode::Down);
        }
        for word in &words {
            assert!(seen.contains(word), "{width}x{height}: yes before {word}");
        }
        assert!(!app.running, "{width}x{height}: it can be answered");
    }
}

/// No key goes past a row that has not been on screen, and text that
/// wraps anew is read anew.
#[test]
fn a_question_cannot_be_skipped_through_or_resized_past() {
    let words: Vec<String> = (0..60).map(|n| format!("word{n:02}")).collect();
    let mut app = clients_app();
    ask(&mut app, &words.join(" "));
    let mut seen = String::new();
    let mut pages = 0;
    while !seen.contains("word59") {
        press(&mut app, KeyCode::Char('y'));
        press(&mut app, KeyCode::End);
        seen.push_str(&frame(&mut app, 80, 7).join("\n"));
        pages += 1;
    }
    assert!(pages > 2);
    assert!(words.iter().all(|word| seen.contains(word)), "{seen}");
    assert!(app.running, "yes counted before the last row was shown");

    let narrow = frame(&mut app, 40, 7).join("\n");
    assert!(narrow.contains("read on"), "{narrow}");
    press(&mut app, KeyCode::Char('y'));
    assert!(app.running, "its rows are not the ones that were read");

    // Too short for any text: only no works.
    let tiny = frame(&mut app, 80, 4).join("\n");
    assert!(tiny.contains("Enlarge the terminal"), "{tiny}");
    press(&mut app, KeyCode::Char('y'));
    assert!(app.running);
    press(&mut app, KeyCode::Char('n'));
    assert!(app.asked().is_none());
}

/// A dialog that needs more rows than the bars leave takes theirs before
/// it cuts any text.
#[test]
fn a_long_question_shows_whole_where_the_frame_has_the_rows() {
    let lines = 18;
    let detail = vec!["x".repeat(62); lines - 1].join(" ");
    let mut app = clients_app();
    ask(&mut app, &detail);
    let text = frame(&mut app, 80, 24).join("\n");
    assert_eq!(text.matches(&"x".repeat(62)).count(), lines - 1, "{text}");
    assert!(text.contains("y confirm") && !text.contains("scroll"));
}

#[test]
fn what_is_asked_about_one_controller_is_not_asked_about_the_next() {
    let mut app = clients_app();
    ask(&mut app, "");
    app.process_action(&Action::ControllerChanged)
        .expect("switch");
    assert!(app.asked().is_none());
}

#[test]
fn a_shown_passphrase_does_not_leave_the_next_prompt_unmasked() {
    let secret = |value: &str| PromptRequest {
        title: "Passphrase".into(),
        initial: value.into(),
        secret: true,
        ..PromptRequest::default()
    };
    let mut app = clients_app();
    app.process_action(&Action::RequestSsidPrompt(secret("first one")))
        .expect("prompt");
    frame(&mut app, 100, 30);
    app.handle_key_event(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL))
        .expect("reveal");
    assert!(frame(&mut app, 100, 30).join("\n").contains("first one"));
    press(&mut app, KeyCode::Esc);
    app.process_action(&Action::RequestSsidPrompt(secret("second one")))
        .expect("prompt");
    let text = frame(&mut app, 100, 30).join("\n");
    assert!(!text.contains("second one"), "{text}");
}

#[test]
fn a_paste_does_not_reach_the_search_behind_the_help() {
    let mut app = clients_app();
    press(&mut app, KeyCode::Char('/'));
    press(&mut app, KeyCode::F(1));
    assert!(app.handle_paste("lamp").is_none());
    assert_eq!(app.search_input.text(), "");
}

/// The list under the pointer or the cursor moves with every update, and
/// only the frame on screen says what is being chosen.
#[test]
fn the_palette_opens_the_entry_that_was_drawn() {
    let wanted = Target::Client("client-7".into());
    let listing = || {
        let mut app = clients_app();
        app.process_action(&Action::TogglePalette).expect("open");
        app.handle_paste("10.40.20");
        app
    };
    let grow = |app: &mut App| {
        app.process_action(&Action::ClientsUpdated(Arc::new(vec![
            fixtures::client(6, "aaa-first", &json!({})),
            fixtures::client(7, "printer-ops", &json!({})),
        ])))
        .expect("update");
    };

    let mut app = listing();
    let rows = frame(&mut app, 100, 30);
    let tap = click_label(&rows, "› 10.40.20", "10.40.20");
    let row = rows
        .iter()
        .position(|row| row.contains("▸ printer-ops"))
        .expect("the first match");
    grow(&mut app);
    let tap = MouseEvent {
        row: u16::try_from(row).expect("row"),
        ..tap
    };
    let action = app.handle_mouse_event(tap).expect("tap");
    assert!(
        matches!(&action, Some(Action::JumpTo(target)) if *target == wanted),
        "{action:?}"
    );

    // Enter takes what the frame shows as selected, and nothing before
    // there is one.
    let mut app = listing();
    assert!(key(&mut app, KeyCode::Enter).is_none());
    frame(&mut app, 100, 30);
    app.process_action(&Action::ClientsUpdated(Arc::new(vec![fixtures::client(
        8,
        "studio-lamp",
        &json!({}),
    )])))
    .expect("the selected client leaves");
    assert!(key(&mut app, KeyCode::Enter).is_none());
    frame(&mut app, 100, 30);
    let action = key(&mut app, KeyCode::Enter);
    assert!(
        matches!(&action, Some(Action::JumpTo(Target::Client(id))) if *id == "client-8".into()),
        "{action:?}"
    );
}

#[test]
fn a_copy_takes_what_was_selected_when_it_was_asked_for() {
    let replace = |app: &mut App| {
        app.process_action(&Action::ClientsUpdated(Arc::new(vec![fixtures::client(
            9,
            "other",
            &json!({}),
        )])))
        .expect("update");
    };

    let mut app = clients_app();
    frame(&mut app, 120, 30);
    let copy = key(&mut app, KeyCode::Char('y')).expect("an action");
    replace(&mut app);
    app.process_action(&copy).expect("copy");
    assert_eq!(app.clipboard.as_deref(), Some("10.40.20.7"));

    // The button in the status bar is about the frame it is on.
    let mut app = clients_app();
    let rows = frame(&mut app, 160, 30);
    replace(&mut app);
    let tap = click_label(&rows, "y copy", "copy");
    let copy = app.handle_mouse_event(tap).expect("tap").expect("a copy");
    app.process_action(&copy).expect("copy");
    assert_eq!(app.clipboard.as_deref(), Some("10.40.20.7"));
}
