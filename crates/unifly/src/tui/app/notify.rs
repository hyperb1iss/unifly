//! Toasts and the notification history behind them.
//!
//! Toasts stack in the bottom-right corner, wrap instead of clipping, and
//! never replace one another, so an error cannot be wiped by the success
//! that lands a moment later. A command in flight shows a progress toast
//! that goes when its result shows. Everything shown is kept in a short history
//! the `n` key opens.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crossterm::event::KeyCode;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};

use super::App;
use crate::tui::action::{Action, Notification, NotificationLevel};
use crate::tui::theme;
use crate::tui::widgets::click::{Click, Hint};
use crate::tui::widgets::modal::Modal;
use crate::tui::widgets::wrap::{wrap, wrap_clamped};

/// Toasts drawn at once; older ones wait in the history.
const MAX_VISIBLE: usize = 4;
/// Notifications the history keeps.
const HISTORY: usize = 50;
/// Text rows one toast may wrap to.
const MAX_ROWS: u16 = 5;
/// Rows at the top of its area the stack never grows into: the screen's
/// border, its toolbar, its column headings, and the first row, which is
/// where the selection starts.
const TOAST_TOP: u16 = 5;
/// A progress toast nobody finished is dropped after this long.
const PROGRESS_LIMIT: Duration = Duration::from_secs(90);

fn ttl(level: NotificationLevel) -> Duration {
    match level {
        NotificationLevel::Info | NotificationLevel::Success => Duration::from_secs(3),
        NotificationLevel::Warning => Duration::from_secs(8),
        NotificationLevel::Error => Duration::from_secs(10),
    }
}

#[derive(Debug)]
struct Toast {
    id: u64,
    notification: Notification,
    shown: Instant,
    /// Whether this is a command still running: it stays until finished.
    progress: bool,
}

impl Toast {
    fn expired(&self) -> bool {
        let limit = if self.progress {
            PROGRESS_LIMIT
        } else {
            ttl(self.notification.level)
        };
        self.shown.elapsed() > limit
    }

    fn sticky(&self) -> bool {
        !self.progress
            && matches!(
                self.notification.level,
                NotificationLevel::Warning | NotificationLevel::Error
            )
    }
}

/// One line of the notification history.
#[derive(Debug)]
struct Past {
    notification: Notification,
    at: jiff::civil::Time,
}

/// The toasts on screen and the history of everything shown.
#[derive(Debug, Default)]
pub(super) struct Notices {
    toasts: VecDeque<Toast>,
    history: VecDeque<Past>,
    next_id: u64,
    /// The last toast begun for a controller the session has left.
    abandoned: u64,
    pub(super) pending_release: Option<String>,
}

impl Notices {
    fn next_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn remember(&mut self, notification: &Notification) {
        if matches!(
            notification.level,
            NotificationLevel::Warning | NotificationLevel::Error
        ) {
            tracing::warn!(message = %notification.message, "notification");
        }
        self.history.push_front(Past {
            notification: notification.clone(),
            at: jiff::ZonedDateTime::now().time(),
        });
        self.history.truncate(HISTORY);
    }

    /// Show a toast as the newest. One that repeats a toast still on
    /// screen takes its place instead of stacking a copy.
    pub(super) fn show(&mut self, notification: Notification) {
        let same = self.toasts.iter().position(|toast| {
            !toast.progress
                && toast.notification.message == notification.message
                && toast.notification.level == notification.level
        });
        let id = if let Some(same) = same.and_then(|at| self.toasts.remove(at)) {
            same.id
        } else {
            self.remember(&notification);
            self.next_id()
        };
        self.push(Toast {
            id,
            notification,
            shown: Instant::now(),
            progress: false,
        });
    }

    /// Show a toast that takes over from toast `id`, when that is still on
    /// screen, and return the id it is under. For a key whose last answer
    /// is the only one that counts.
    pub(super) fn show_over(&mut self, id: Option<u64>, notification: Notification) -> Option<u64> {
        let message = notification.message.clone();
        self.toasts
            .retain(|toast| Some(toast.id) != id || toast.notification.message == message);
        self.show(notification);
        self.toasts
            .iter()
            .find(|toast| toast.notification.message == message)
            .map(|toast| toast.id)
    }

    fn push(&mut self, toast: Toast) {
        self.toasts.push_back(toast);
        while self.toasts.len() > MAX_VISIBLE {
            // Drop the oldest toast that is not an unread warning or error,
            // and the oldest of all when every one is. The toast that just
            // arrived is never the one to go.
            let older = self.toasts.len() - 1;
            let drop = self
                .toasts
                .iter()
                .take(older)
                .position(|toast| !toast.sticky())
                .unwrap_or(0);
            self.toasts.remove(drop);
        }
    }

    /// Show a progress toast for work that just started, and return the id
    /// its result is delivered under.
    pub(super) fn begin(&mut self, message: String) -> u64 {
        let id = self.next_id();
        self.push(Toast {
            id,
            notification: Notification {
                message,
                level: NotificationLevel::Info,
            },
            shown: Instant::now(),
            progress: true,
        });
        id
    }

    /// Show the result of the work behind progress toast `id` in place of
    /// it. The result is news however long the work took, so it is the
    /// newest toast: where the progress toast stood, a short terminal
    /// could have no room for it, and it would expire undrawn.
    /// For work the session has left behind, only that it failed is news.
    pub(super) fn finish(&mut self, id: Option<u64>, notification: Notification) {
        if let Some(id) = id {
            if id <= self.abandoned {
                if notification.failed() {
                    self.show(Notification::left_behind());
                }
                return;
            }
            self.dismiss(id);
        }
        self.show(notification);
    }

    /// Forget the work in flight, for when its controller is no longer the
    /// one on screen.
    pub(super) fn abandon_work(&mut self) {
        self.toasts.retain(|toast| !toast.progress);
        self.abandoned = self.next_id;
    }

    pub(super) fn dismiss(&mut self, id: u64) {
        self.toasts.retain(|toast| toast.id != id);
    }

    /// Dismiss every warning and error toast.
    pub(super) fn dismiss_sticky(&mut self) {
        self.toasts.retain(|toast| !toast.sticky());
    }

    pub(super) fn has_sticky(&self) -> bool {
        self.toasts.iter().any(Toast::sticky)
    }

    /// Drop toasts whose time is up. Returns whether any went.
    pub(super) fn expire(&mut self) -> bool {
        let before = self.toasts.len();
        self.toasts.retain(|toast| !toast.expired());
        self.toasts.len() != before
    }

    pub(super) fn is_empty(&self) -> bool {
        self.toasts.is_empty()
    }

    /// The newest toast's text, for tests.
    #[cfg(test)]
    pub(super) fn latest(&self) -> Option<&Notification> {
        self.toasts.back().map(|toast| &toast.notification)
    }

    #[cfg(test)]
    pub(super) fn messages(&self) -> Vec<&str> {
        self.toasts
            .iter()
            .map(|toast| toast.notification.message.as_str())
            .collect()
    }
}

fn level_style(level: NotificationLevel, progress: bool) -> (ratatui::style::Color, &'static str) {
    if progress {
        return (theme::accent_secondary(), "\u{25D0}");
    }
    match level {
        NotificationLevel::Success => (theme::success(), "\u{2713}"),
        NotificationLevel::Error => (theme::error(), "\u{2717}"),
        NotificationLevel::Warning => (theme::warning(), "!"),
        NotificationLevel::Info => (theme::accent_secondary(), "i"),
    }
}

fn text_lines(lines: Vec<String>) -> Vec<Line<'static>> {
    lines.into_iter().map(Line::from).collect()
}

impl App {
    /// Show a toast. Every toast passes through here, so its text is
    /// sanitized once for all of them.
    pub(super) fn show_notification(&mut self, notification: Notification) {
        let Notification { message, level } = notification;
        let message = self.shown_text(&message);
        self.notices.show(Notification { message, level });
    }

    /// Start a progress toast and return the id to finish it with.
    pub(super) fn begin_progress(&mut self, message: &str) -> u64 {
        let message = self.shown_text(message);
        self.notices.begin(message)
    }

    pub(super) fn finish_progress(&mut self, id: Option<u64>, notification: &Notification) {
        let message = self.shown_text(&notification.message);
        self.notices.finish(
            id,
            Notification {
                message,
                level: notification.level,
            },
        );
    }

    pub(super) fn has_sticky_notification(&self) -> bool {
        self.notices.has_sticky()
    }

    /// A release notice can wait for space. Measure the full text before
    /// starting the toast timer so a clipped link never counts as delivery.
    fn offer_release(&mut self, text_width: u16, room: u16) {
        let Some(message) = &self.notices.pending_release else {
            return;
        };
        if self.keys_held() {
            return;
        }
        let rows = room.saturating_sub(2).min(MAX_ROWS);
        if wrap(message, usize::from(text_width)).len() <= usize::from(rows)
            && let Some(message) = self.notices.pending_release.take()
        {
            self.show_notification(Notification::info(message));
        }
    }

    /// Draw the toast stack up from the bottom-right corner, newest at the
    /// bottom, clear of the bars below. A screen's toolbar, headings, and
    /// selection start at the top, so this is the corner that hides the
    /// least of what a toast is about. A tap on a toast dismisses it.
    pub(super) fn render_toasts(&mut self, frame: &mut Frame, area: Rect) {
        if area.width < 12 || area.height < 4 {
            return;
        }
        let width = area.width.saturating_sub(4).min(64);
        let text_width = width.saturating_sub(6);
        let x = area.right().saturating_sub(width.saturating_add(2));
        let floor = area.bottom().saturating_sub(1);
        // A short terminal spares fewer rows, so a toast still fits.
        let spared = TOAST_TOP.min(area.height / 3);
        let mut room = floor.saturating_sub(area.y.saturating_add(spared));
        self.offer_release(text_width, room);
        if self.notices.is_empty() {
            return;
        }

        // When the stack is taller than the screen the newest toasts are
        // the ones drawn: a result must not hide under older errors.
        let wrapped: Vec<Vec<String>> = self
            .notices
            .toasts
            .iter()
            .map(|toast| {
                wrap_clamped(
                    &toast.notification.message,
                    usize::from(text_width),
                    usize::from(MAX_ROWS),
                )
            })
            .collect();
        let mut first = wrapped.len();
        let mut y = floor;
        for lines in wrapped.iter().rev() {
            let height = u16::try_from(lines.len())
                .unwrap_or(MAX_ROWS)
                .saturating_add(2);
            if height > room {
                break;
            }
            room -= height;
            y -= height;
            first -= 1;
        }

        for (toast, lines) in self.notices.toasts.iter().zip(wrapped).skip(first) {
            let rows = u16::try_from(lines.len()).unwrap_or(MAX_ROWS);
            let height = rows.saturating_add(2);
            // A short message gets a toast as wide as it needs.
            let longest = lines.iter().map(|line| Line::from(line.as_str()).width());
            let needed = u16::try_from(longest.max().unwrap_or(0))
                .unwrap_or(u16::MAX)
                .saturating_add(6);
            let toast_width = needed.clamp(18.min(width), width);
            let rect = Rect::new(
                x.saturating_add(width - toast_width),
                y,
                toast_width,
                height,
            )
            .intersection(area);
            self.hits
                .push(rect, Click::Action(Action::DismissToast(toast.id)));

            let (color, icon) = level_style(toast.notification.level, toast.progress);
            frame.render_widget(Clear, rect);
            let block = Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(color))
                .style(Style::default().bg(theme::bg_base()));
            let inner = block.inner(rect);
            frame.render_widget(block, rect);

            let icon_area = Rect {
                width: 3.min(inner.width),
                ..inner
            };
            frame.render_widget(
                Paragraph::new(Span::styled(
                    format!(" {icon} "),
                    Style::default().fg(color),
                )),
                icon_area,
            );
            let text_area = Rect {
                x: inner.x.saturating_add(3),
                width: inner.width.saturating_sub(4),
                ..inner
            };
            frame.render_widget(
                Paragraph::new(text_lines(lines))
                    .style(Style::default().fg(theme::text_secondary())),
                text_area,
            );
            y = y.saturating_add(height);
        }
    }

    /// Draw the notification history: everything shown this session,
    /// newest first, in full. One longer than its box scrolls.
    pub(super) fn render_notices_overlay(&mut self, frame: &mut Frame, area: Rect) {
        let width = 76u16.min(area.width.saturating_sub(2));
        let text_width = usize::from(width).saturating_sub(4 + STAMP_WIDTH);
        let mut lines = history_lines(&self.notices.history, text_width);
        if lines.is_empty() {
            lines.push(Line::from(Span::styled(
                "Nothing yet. Results and errors from this session land here.",
                theme::key_hint(),
            )));
        }

        // Both borders and a blank row above and below.
        let height = u16::try_from(lines.len() + 4).unwrap_or(u16::MAX);
        let mut keys = vec![Hint::button("Esc", "close", KeyCode::Esc)];
        if height > area.height.saturating_sub(2) {
            keys.insert(0, Hint::info("\u{2191}/\u{2193}", "scroll"));
        }
        let inner = Modal::new("Notifications").footer(&keys).draw(
            frame,
            area,
            (width, height),
            &mut self.hits,
        );
        let inner = Rect {
            y: inner.y.saturating_add(1),
            height: inner.height.saturating_sub(2),
            ..inner
        };
        let first = self.overlay_first_row(lines.len(), inner.height);
        frame.render_widget(Paragraph::new(lines).scroll((first, 0)), inner);
    }
}

/// Columns a history row spends on its time and icon.
const STAMP_WIDTH: usize = 12;

/// The history as rows of text, each message under its own time.
fn history_lines(history: &VecDeque<Past>, text_width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for past in history {
        let (color, icon) = level_style(past.notification.level, false);
        let mut lead = vec![
            Span::styled(
                format!("{}  ", past.at.strftime("%H:%M:%S")),
                theme::key_hint(),
            ),
            Span::styled(format!("{icon} "), Style::default().fg(color)),
        ];
        for text in wrap(&past.notification.message, text_width) {
            let mut line = std::mem::replace(&mut lead, vec![Span::raw(" ".repeat(STAMP_WIDTH))]);
            line.push(Span::styled(
                text,
                Style::default().fg(theme::text_secondary()),
            ));
            lines.push(Line::from(line));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::screen::ScreenId;
    use crate::tui::table::render_lines;

    use crate::tui::app::focus::Overlay;

    fn app() -> App {
        let mut app = App::new(None, None, false, true);
        app.active_screen = ScreenId::Dashboard;
        app
    }

    #[test]
    fn update_waits_for_a_visible_toast_after_resize() {
        let mut app = app();
        let link = "https://github.com/hyperb1iss/unifly/releases/latest";
        app.notices.pending_release = Some(format!(
            "unifly 100.0.0 available (installed 0.16.0)  {link}"
        ));
        for (width, height, help) in [(80, 8, false), (12, 24, false), (80, 24, true)] {
            app.overlay = help.then_some(Overlay::Help);
            let _ = render_lines(width, height, |frame, _| app.render(frame));
            assert!(app.notices.pending_release.is_some());
            assert!(app.notices.is_empty());
        }
        app.overlay = None;
        let text = render_lines(80, 24, |frame, _| app.render(frame)).join("\n");
        assert!(text.contains("100.0.0 available") && text.contains(link));
        assert!(app.notices.pending_release.is_none());
    }

    #[test]
    fn a_long_error_wraps_instead_of_losing_its_reason() {
        let mut app = app();
        let reason = "Validation failed: IPv4 and DHCP server settings require a \
                      gateway- or switch-managed network";
        app.show_notification(Notification::error(reason));
        let text = render_lines(80, 24, |frame, _| app.render(frame)).join("\n");
        for word in ["Validation", "gateway-", "switch-managed", "network"] {
            assert!(text.contains(word), "{word} missing:\n{text}");
        }
    }

    #[test]
    fn an_error_survives_the_success_that_lands_after_it() {
        let mut app = app();
        app.show_notification(Notification::error("stats failed"));
        app.show_notification(Notification::success("Restart sent to sw-core"));
        assert_eq!(
            app.notices.messages(),
            ["stats failed", "Restart sent to sw-core"]
        );

        // Past the cap, routine toasts go before an unread error does.
        for index in 0..MAX_VISIBLE {
            app.show_notification(Notification::info(format!("info {index}")));
        }
        assert_eq!(app.notices.toasts.len(), MAX_VISIBLE);
        assert!(app.notices.messages().contains(&"stats failed"));
    }

    #[test]
    fn the_newest_toast_is_never_the_one_dropped_or_hidden() {
        let mut app = app();
        for index in 0..MAX_VISIBLE {
            app.show_notification(Notification::error(format!(
                "error {index}: a long reason that wraps over several rows of the toast so \
                 that four of them cannot all fit on a short terminal at the same time"
            )));
        }
        app.show_notification(Notification::success("Restart sent to sw-core"));
        assert_eq!(
            app.notices.messages().last().copied(),
            Some("Restart sent to sw-core"),
            "the arriving toast was evicted"
        );

        let text = render_lines(80, 16, |frame, _| app.render(frame)).join("\n");
        assert!(text.contains("Restart sent to sw-core"), "{text}");
    }

    #[test]
    fn a_repeated_toast_restarts_instead_of_stacking() {
        let mut app = app();
        for _ in 0..3 {
            app.show_notification(Notification::error("WiFi neighbors: no session"));
        }
        assert_eq!(app.notices.toasts.len(), 1);
        assert_eq!(app.notices.history.len(), 1);
    }

    #[test]
    fn a_result_takes_over_its_progress_toast() {
        let mut app = app();
        let id = app.begin_progress("Restarting sw-core\u{2026}");
        assert!(!app.has_sticky_notification());
        app.finish_progress(Some(id), &Notification::error("sw-core did not answer"));
        assert_eq!(app.notices.messages(), ["sw-core did not answer"]);
        assert!(app.has_sticky_notification());

        // A result with no progress toast left still shows.
        app.finish_progress(Some(999), &Notification::success("done"));
        assert_eq!(app.notices.toasts.len(), 2);
    }

    /// Errors that came in while a command ran fill a short terminal, and
    /// what the command came to still has to be read before it expires.
    #[test]
    fn a_result_shows_over_what_arrived_while_the_command_ran() {
        let mut app = app();
        let id = app.begin_progress("Restarting sw-core\u{2026}");
        for index in 0..3 {
            app.show_notification(Notification::error(format!(
                "error {index}: a long reason that wraps over several rows of the toast so \
                 that three of them cannot all fit on a short terminal at the same time"
            )));
        }
        let result = Notification::success("Restart sent to sw-core");
        app.finish_progress(Some(id), &result);
        let text = render_lines(80, 16, |frame, _| app.render(frame)).join("\n");
        assert!(text.contains(&result.message), "{text}");
        assert!(!text.contains("Restarting"), "{text}");

        // So does one that says the same as a toast buried since.
        for index in 3..5 {
            app.show_notification(Notification::error(format!("error {index}")));
        }
        app.show_notification(result.clone());
        let messages = app.notices.messages();
        assert_eq!(messages.last(), Some(&result.message.as_str()));
        let copies = messages.iter().filter(|held| **held == result.message);
        assert_eq!(copies.count(), 1, "{messages:?}");
    }

    #[test]
    fn the_history_keeps_what_the_toasts_dropped() {
        let mut app = app();
        app.show_notification(Notification::error("first failure, with its whole reason"));
        app.notices.dismiss_sticky();
        assert!(app.notices.is_empty());

        app.open(Overlay::Notices);
        let text = render_lines(100, 30, |frame, _| app.render(frame)).join("\n");
        assert!(text.contains("Notifications"), "{text}");
        assert!(
            text.contains("first failure, with its whole reason"),
            "{text}"
        );
    }

    /// A toast says what a key just did to the selected row, so it must
    /// not hide that row, the toolbar over it, or the bars below.
    #[test]
    fn toasts_stay_clear_of_the_bars_and_the_top_of_a_list() {
        let mut app = app();
        app.active_screen = ScreenId::Devices;
        let bare = render_lines(80, 24, |frame, _| app.render(frame));
        for index in 0..MAX_VISIBLE {
            app.show_notification(Notification::error(format!(
                "failure {index}, whose reason is long enough to need a second row here"
            )));
        }
        let rows = render_lines(80, 24, |frame, _| app.render(frame));
        let shown = rows.join("\n");
        assert!(shown.contains("failure 3"), "{shown}");
        let top = usize::from(TOAST_TOP);
        assert_eq!(rows[..top], bare[..top], "{shown}");
        assert_eq!(rows[21..], bare[21..], "{shown}");
    }

    /// The history opens at its newest entry and scrolls to the oldest
    /// when the terminal cannot show it all.
    #[test]
    fn a_history_longer_than_its_box_scrolls_to_the_end() {
        let mut app = app();
        for index in 0..30 {
            app.show_notification(Notification::info(format!("result {index:02}")));
        }
        app.open(Overlay::Notices);
        let press = |app: &mut App, key| {
            app.handle_key_event(KeyCode::Char(key).into())
                .expect("key");
        };
        let shown = |app: &mut App| render_lines(80, 24, |frame, _| app.render(frame)).join("\n");
        let first = shown(&mut app);
        assert!(
            first.contains("result 29") && !first.contains("result 00"),
            "{first}"
        );
        assert!(first.contains("scroll"), "{first}");

        press(&mut app, 'G');
        let last = shown(&mut app);
        assert!(
            last.contains("result 00") && !last.contains("result 29"),
            "{last}"
        );
        press(&mut app, 'k');
        assert!(shown(&mut app).contains("result 01"));
    }
}
