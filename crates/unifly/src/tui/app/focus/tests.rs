use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::tui::action::{Access, NetworksSubTab};
use crate::tui::app::Target;
use crate::tui::forms::controller_profile::DraftField;
use crate::tui::forms::probe::{FailureKind, ProbeFailure};
use crate::tui::screens::devices::fixtures;
use crate::tui::widgets::click::click_label;
use crossterm::event::KeyModifiers;

fn frame(app: &mut App, width: u16, height: u16) -> Vec<String> {
    app.frame(width, height)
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

/// Something from the background, by the way the run loop gets it.
fn arrive(app: &mut App, action: Action) {
    app.deliveries().send(action);
    app.run_queued().expect("nothing of the user's");
}

fn clients(app: &mut App, listed: &[(u8, &str)]) {
    let listed = listed
        .iter()
        .map(|(n, name)| fixtures::client(*n, name, &json!({})))
        .collect();
    arrive(app, Action::ClientsUpdated(Arc::new(listed)));
}

/// Take in what arrived and draw it. Returns a moment while it was being
/// drawn, when the terminal still showed the frame before.
fn next_frame(app: &mut App) -> Instant {
    app.take_arrivals().expect("arrivals");
    let drawing = Instant::now();
    app.frame(120, 30);
    drawing
}

fn key_at(app: &mut App, code: KeyCode, at: Instant) -> Option<Action> {
    app.key_received(code.into(), at).expect("key")
}

#[test]
fn what_arrives_waits_for_the_next_frame() {
    let mut app = clients_app();
    frame(&mut app, 120, 30);
    app.needs_redraw = false;
    clients(&mut app, &[(9, "other")]);
    arrive(&mut app, Action::ShowNetwork("net-1".into()));
    assert_eq!(app.active_screen, ScreenId::Clients);
    let copy = key(&mut app, KeyCode::Char('y')).expect("an action");
    app.process_action(&copy).expect("copy");
    assert_eq!(app.clipboard.as_deref(), Some("10.40.20.7"), "as drawn");

    // The frame takes it all in, in order, though nothing else asked for one.
    app.needs_redraw = false;
    app.take_arrivals().expect("arrivals");
    assert!(app.arrivals.is_empty() && app.should_draw());
    assert!(frame(&mut app, 120, 30).join("\n").contains("other"));
}

/// A `y` waiting behind the frame that shows a question was pressed on the
/// frame before it.
#[test]
fn yes_to_a_question_counts_from_when_it_was_on_screen() {
    let mut app = clients_app();
    next_frame(&mut app);
    arrive(
        &mut app,
        Action::ShowConfirm(ConfirmRequest::new("Delete network Studio?", Action::Quit)),
    );
    let drawing = next_frame(&mut app);
    assert!(app.asked().is_some());
    assert!(key_at(&mut app, KeyCode::Char('y'), drawing).is_none());
    assert!(key_at(&mut app, KeyCode::Esc, drawing).is_none());
    assert!(app.asked().is_some(), "answered before it was shown");
    app.key_run = KeyRun::default();
    assert!(matches!(
        key_at(&mut app, KeyCode::Char('y'), Instant::now()),
        Some(Action::Quit)
    ));
}

/// The same holds for the last row of a question that has to be scrolled,
/// which the user's own key brings up.
#[test]
fn yes_counts_from_the_frame_with_the_last_row() {
    let mut app = clients_app();
    ask(&mut app, &vec!["word"; 90].join(" "));
    let mut drawing = Instant::now();
    while !matches!(&app.overlay, Some(Overlay::Confirm(confirm)) if confirm.whole()) {
        drawing = Instant::now();
        app.frame(80, 7);
        key_at(&mut app, KeyCode::PageDown, Instant::now());
    }
    assert!(key_at(&mut app, KeyCode::Char('y'), drawing).is_none());
    app.key_run = KeyRun::default();
    assert!(key_at(&mut app, KeyCode::Char('y'), Instant::now()).is_some());
}

#[test]
fn a_key_is_dropped_only_when_the_background_moved_what_it_is_for() {
    let list = &[(7, "printer-ops"), (8, "studio-lamp")];
    let copied = |app: &mut App, at| {
        app.clipboard = None;
        if let Some(action) = key_at(app, KeyCode::Char('y'), at) {
            app.process_action(&action).expect("copy");
        }
        app.clipboard.take()
    };
    let mut app = clients_app();
    next_frame(&mut app);

    // An update that leaves the selection alone costs no key.
    clients(&mut app, &[(7, "printer-ops"), (8, "renamed")]);
    let drawing = next_frame(&mut app);
    assert_eq!(copied(&mut app, drawing).as_deref(), Some("10.40.20.7"));

    // Nor do the user's own moves, however far ahead of the frame.
    let was = app.aim();
    key_at(&mut app, KeyCode::Char('j'), drawing);
    assert!(app.aim() != was, "the cursor moved");
    key_at(&mut app, KeyCode::Char('k'), drawing);
    assert!(app.aim() == was, "and moved back");
    key_at(&mut app, KeyCode::Char('j'), drawing);
    let drawing = next_frame(&mut app);
    assert_eq!(copied(&mut app, drawing).as_deref(), Some("10.40.20.8"));

    // The selected client leaves: the key was for it, not for its heir.
    clients(&mut app, &list[..1]);
    let drawing = next_frame(&mut app);
    assert_eq!(copied(&mut app, drawing), None);
    let quit = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    let quit = app.key_received(quit, drawing).expect("key");
    assert!(matches!(quit, Some(Action::Quit)), "always works: {quit:?}");
    assert_eq!(
        copied(&mut app, Instant::now()).as_deref(),
        Some("10.40.20.7")
    );
}

/// A form that closes behind its save leaves the list with the keyboard,
/// and what was typed into the form is not a command to the list.
#[test]
fn typing_does_not_spill_out_of_a_form_that_closed() {
    let mut app = App::new(None, None, false, true);
    app.process_action(&Action::SwitchScreen(ScreenId::Networks))
        .expect("screen");
    app.process_action(&Action::NetworksSubTab(NetworksSubTab::Dns))
        .expect("sub-tab");
    app.process_action(&Action::AccessUpdated(Access {
        integration: true,
        session: true,
        live_events: true,
    }))
    .expect("access");
    let typing = App::active_screen_captures_input;
    next_frame(&mut app);
    // `c` opens the form, and typing into it can be ahead of its frame.
    key_at(&mut app, KeyCode::Char('c'), Instant::now());
    key_at(&mut app, KeyCode::Tab, Instant::now());
    app.paste_received("nas.example", Instant::now());
    key_at(&mut app, KeyCode::Tab, Instant::now());
    app.paste_received("10.40.20.5", Instant::now());
    let sent = key_at(&mut app, KeyCode::Enter, Instant::now()).expect("a write");
    app.forward_to_screen(ScreenId::Networks, &sent)
        .expect("the form waits for the answer");
    assert!(typing(&app));
    next_frame(&mut app);

    arrive(&mut app, Action::ServiceCreated(Ok(None)));
    let drawing = next_frame(&mut app);
    assert!(!typing(&app), "the form is closed");
    key_at(&mut app, KeyCode::Char('c'), drawing);
    assert!(!typing(&app), "typed into the form, not at the list");
    key_at(&mut app, KeyCode::Char('c'), Instant::now());
    assert!(typing(&app));
}

/// A connection test in setup ends by itself, and the same key can then do
/// something else: `t` accepts any certificate from now on.
#[test]
fn a_key_from_before_a_test_ended_does_not_answer_how_it_ended() {
    let mut app = App::new(None, None, false, true);
    let press = |app: &mut App, code: KeyCode, at: Instant| {
        if let Some(action) = key_at(app, code, at) {
            app.process_action(&action).expect("action");
        }
    };
    for typed in ["", "", "https://10.0.0.1", "typed-key"] {
        next_frame(&mut app);
        for ch in typed.chars() {
            press(&mut app, KeyCode::Char(ch), Instant::now());
        }
        press(&mut app, KeyCode::Enter, Instant::now());
    }
    next_frame(&mut app);
    // Only the running test's generation is taken.
    for generation in 0..4 {
        let failed = ProbeFailure {
            kind: FailureKind::Tls,
            summary: "The certificate could not be verified.".into(),
            next_step: "Press t to accept it.".into(),
            detail: None,
            sites: Vec::new(),
            field: Some(DraftField::Insecure),
        };
        arrive(
            &mut app,
            Action::SetupProbeFinished {
                generation,
                result: Box::new(Err(failed)),
            },
        );
    }
    let drawing = next_frame(&mut app);
    let failed = |app: &mut App| {
        app.frame(120, 30)
            .join("\n")
            .contains("could not be verified")
    };
    assert!(failed(&mut app));
    press(&mut app, KeyCode::Char('t'), drawing);
    assert!(failed(&mut app), "the offer was not on screen yet");
    press(&mut app, KeyCode::Char('t'), Instant::now());
    assert!(!failed(&mut app), "it tests again without the check");
}

/// What is typed goes to the field, whatever happens to the row behind it.
#[test]
fn typing_in_the_search_survives_a_moved_selection() {
    let mut app = clients_app();
    press(&mut app, KeyCode::Char('/'));
    next_frame(&mut app);
    clients(&mut app, &[(8, "studio-lamp")]);
    let drawing = next_frame(&mut app);
    for ch in "lamp".chars() {
        key_at(&mut app, KeyCode::Char(ch), drawing);
    }
    assert_eq!(app.search_input.text(), "lamp");
}

#[test]
fn a_click_lands_on_the_row_it_was_aimed_at_or_nowhere() {
    let mut app = clients_app();
    let rows = app.frame(120, 30);
    let click = click_label(&rows, "studio-lamp", "studio-lamp");
    let selected = |app: &App| app.copyable()[0].value.clone();
    clients(
        &mut app,
        &[(7, "printer-ops"), (9, "rack"), (8, "studio-lamp")],
    );
    let drawing = next_frame(&mut app);
    app.mouse_received(click, drawing).expect("click");
    assert_eq!(selected(&app), "10.40.20.7", "another client is there now");
    app.mouse_received(click, Instant::now()).expect("click");
    assert_eq!(selected(&app), "10.40.20.9", "a click on what is drawn");
}

/// The hints at the bottom read the same whatever is selected, and are
/// about the selection.
#[test]
fn a_tapped_hint_is_for_the_record_that_was_selected() {
    for (button, word) in [("b block", "block"), ("y copy", "copy")] {
        let mut app = clients_app();
        let rows = app.frame(160, 30);
        let tap = click_label(&rows, button, word);
        // As many clients as before, so that the hints read the same.
        clients(&mut app, &[(8, "studio-lamp"), (9, "other")]);
        app.take_arrivals().expect("arrivals");
        let drawing = Instant::now();
        assert_eq!(app.frame(160, 30).last(), rows.last());
        let mut tapped = |at| app.mouse_received(tap, at).expect("tap");
        assert!(tapped(drawing).is_none(), "{button} is for the one before");
        assert!(tapped(Instant::now()).is_some(), "{button}");
    }
}

/// The palette's cursor stays on its entry through an update, and `Enter`
/// is not for the entry that takes its place when it leaves.
#[test]
fn the_palette_opens_the_entry_that_was_drawn() {
    let chosen = |action: Option<Action>| match action {
        Some(Action::JumpTo(Target::Client(id))) => Some(id.to_string()),
        _ => None,
    };
    let mut app = clients_app();
    app.process_action(&Action::TogglePalette).expect("open");
    next_frame(&mut app);
    app.handle_paste("10.40.20");
    let typed = Instant::now();
    assert_eq!(
        chosen(key_at(&mut app, KeyCode::Enter, typed)).as_deref(),
        Some("client-7"),
        "typing and Enter can both be ahead of the frame"
    );

    clients(&mut app, &[(6, "aaa-first"), (7, "printer-ops")]);
    let drawing = next_frame(&mut app);
    assert_eq!(
        chosen(key_at(&mut app, KeyCode::Enter, drawing)).as_deref(),
        Some("client-7")
    );
    clients(&mut app, &[(8, "studio-lamp")]);
    let drawing = next_frame(&mut app);
    assert!(key_at(&mut app, KeyCode::Enter, drawing).is_none());
    assert_eq!(
        chosen(key_at(&mut app, KeyCode::Enter, Instant::now())).as_deref(),
        Some("client-8")
    );
    key_at(&mut app, KeyCode::Char('.'), drawing);
    let rows = app.frame(120, 30).join("\n");
    assert!(
        rows.contains("\u{203a} 10.40.20."),
        "typing goes on: {rows}"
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
