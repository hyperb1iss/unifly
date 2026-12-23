//! When the TUI event loop draws.

use std::time::{Duration, Instant};

/// Between looks at what arrived in the background.
const IDLE: Duration = Duration::from_millis(33);
/// Between frames while an effect runs, 60 a second.
const ANIMATING: Duration = Duration::from_micros(16_667);
/// Longest a stream of input holds a frame back.
const HELD_BACK: Duration = Duration::from_millis(100);

pub(super) fn should_draw(needs_redraw: bool, effects_active: bool) -> bool {
    needs_redraw || effects_active
}

/// Says when the next frame is due. The loop asks it instead of reading
/// frames from a queue, where a slow one would leave a pile of stale ones.
pub(super) struct FrameClock {
    due: Instant,
}

impl FrameClock {
    pub(super) fn new(now: Instant) -> Self {
        Self { due: now }
    }

    pub(super) fn due(&self) -> Instant {
        self.due
    }

    /// Input came in: show what it did next, not on the coming beat.
    pub(super) fn hurry(&mut self, now: Instant) {
        self.due = self.due.min(now);
    }

    /// Whether the frame has to come before any more input.
    pub(super) fn overdue(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.due) >= HELD_BACK
    }

    /// The frame is out. Beats it missed are skipped, not made up for.
    pub(super) fn advance(&mut self, now: Instant, animating: bool) {
        let beat = if animating { ANIMATING } else { IDLE };
        self.due = (self.due + beat).max(now);
    }
}

#[cfg(test)]
mod tests;
