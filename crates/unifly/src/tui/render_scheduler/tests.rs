use super::*;

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

#[test]
fn static_clean_frame_does_not_draw() {
    assert!(!should_draw(false, false));
}

#[test]
fn redraw_request_draws() {
    assert!(should_draw(true, false));
}

#[test]
fn active_effect_draws() {
    assert!(should_draw(false, true));
}

#[test]
fn an_effect_runs_at_an_even_sixty_frames_a_second() {
    let start = Instant::now();
    let mut clock = FrameClock::new(start);
    for _ in 0..60 {
        // Drawing takes some of each beat, never the same share.
        let drawn = clock.due() + ms(3);
        clock.advance(drawn, true);
    }
    let second = clock.due() - start;
    assert!(second.abs_diff(ms(1000)) < ms(1), "{second:?}");
}

#[test]
fn a_slow_frame_is_followed_by_one_frame_not_a_burst() {
    let start = Instant::now();
    let mut clock = FrameClock::new(start);
    let drawn = start + ms(90);
    clock.advance(drawn, true);
    assert_eq!(clock.due(), drawn);
    clock.advance(drawn + ms(1), true);
    assert_eq!(clock.due(), drawn + ANIMATING);
}

#[test]
fn input_brings_the_next_frame_forward() {
    let start = Instant::now();
    let mut clock = FrameClock::new(start);
    clock.advance(start, false);
    assert_eq!(clock.due(), start + IDLE);
    clock.hurry(start + ms(5));
    assert_eq!(clock.due(), start + ms(5));
    // Input after the frame is due does not put it off.
    clock.hurry(start + ms(20));
    assert_eq!(clock.due(), start + ms(5));
}

#[test]
fn input_that_never_stops_cannot_hold_the_frame_back() {
    let start = Instant::now();
    let mut clock = FrameClock::new(start);
    clock.hurry(start);
    assert!(!clock.overdue(start + ms(99)));
    assert!(clock.overdue(start + ms(100)));
}
