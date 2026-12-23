//! The diagnosis of one client, opened with `D` on the Clients screen. It
//! takes the screen's place until it closes, with the tab and status bars
//! still around it.
//!
//! Each view owns its fetch. Closing it cancels the request and drops its
//! receiver, so even a late result cannot land on another client.

mod view;

use crossterm::event::{KeyCode, KeyEvent};
use jiff::tz::TimeZone;
use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use unifly_api::MacAddress;

use self::view::View;
use super::App;
use super::navigation::is_ctrl;
use crate::cli::diagnosis::{Diagnosis, collect};
use crate::tui::action::{Action, Notification};
use crate::tui::copy::Copyable;
use crate::tui::theme;
use crate::tui::widgets::click::Hint;
use crate::tui::widgets::detail_grid::render_empty;

/// How far back the history goes: a week.
const HOURS: u32 = 7 * 24;

/// Width from which the history sits beside the facts instead of under
/// them.
const WIDE: u16 = 130;

/// Columns the facts take beside the history.
const FACTS_COLUMNS: u16 = 54;

/// Columns kept clear between the facts and the history.
const GUTTER: u16 = 3;

/// The keys the view answers, for the help overlay.
pub(super) const HELP: &[(&str, &str)] = &[
    ("j/k  \u{2191}/\u{2193}", "Scroll"),
    ("^d/^u", "Half a page down, up"),
    ("g/G", "Top, bottom"),
    ("^r", "Read it again"),
    ("Esc  D  q", "Back"),
    ("^c", "Quit"),
];

/// The app-wide keys that mean something else here, or nothing.
pub(super) const TAKEN: &[&str] = &["Esc", "/", "^r", "q  ^c"];

enum Report {
    Reading,
    Ready(Box<Diagnosis>),
    Failed,
}

pub(super) struct Panel {
    /// The client as the screen names it, which a redacting session makes
    /// a stand-in for the real one.
    shown: MacAddress,
    request: JoinHandle<()>,
    reply: oneshot::Receiver<Diagnosis>,
    report: Report,
    scroll: usize,
    /// Rows of the scrolling part on screen, for paging.
    page: usize,
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.request.abort();
    }
}

impl App {
    pub(super) fn diagnose_client(&mut self, shown: &MacAddress) {
        let Some(controller) = self.controller.clone() else {
            self.show_notification(Notification::error("Not connected"));
            return;
        };
        let sanitizer = self.sanitizer.clone();
        let mac = match &sanitizer {
            None => shown.clone(),
            Some(s) => {
                let Some(real) = s.client_mac(shown) else {
                    self.show_notification(Notification::info(
                        "Cannot identify this redacted client",
                    ));
                    return;
                };
                real
            }
        };
        let deliveries = self.deliveries();
        let (send, reply) = oneshot::channel();
        let request = tokio::spawn(async move {
            let report = collect(&controller, mac, HOURS, sanitizer.as_deref()).await;
            if send.send(report).is_ok() {
                deliveries.send(Action::Invalidate);
            }
        });
        self.diagnosis = Some(Panel {
            shown: shown.clone(),
            request,
            reply,
            report: Report::Reading,
            scroll: 0,
            page: 1,
        });
    }

    /// Keys while a diagnosis is open. What the view does not use goes to
    /// the app-wide keys, and never to the client list behind it.
    pub(super) fn diagnosis_key(&mut self, key: KeyEvent) -> Option<Action> {
        let panel = self.diagnosis.as_mut()?;
        if is_ctrl(key, 'r') {
            let shown = panel.shown.clone();
            self.diagnose_client(&shown);
            return None;
        }
        if is_ctrl(key, 'd') || is_ctrl(key, 'u') {
            panel.half_page(is_ctrl(key, 'd'));
            return None;
        }
        if is_ctrl(key, 'k') {
            return Some(Action::TogglePalette);
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q' | 'D') => self.diagnosis = None,
            KeyCode::Down | KeyCode::Char('j') => panel.scroll(1),
            KeyCode::Up | KeyCode::Char('k') => panel.scroll(-1),
            KeyCode::PageDown => panel.half_page(true),
            KeyCode::PageUp => panel.half_page(false),
            KeyCode::Home | KeyCode::Char('g') => panel.scroll = 0,
            KeyCode::End | KeyCode::Char('G') => panel.scroll = usize::MAX,
            KeyCode::F(1) => return Some(Action::ToggleHelp),
            KeyCode::Char('/') => {}
            _ => return self.handle_global_key_event(key),
        }
        None
    }
}

impl Panel {
    /// What `y` copies: the client the view is about, which need not be
    /// the row selected behind it.
    pub(super) fn copyable(&self) -> Vec<Copyable> {
        vec![Copyable::new("MAC", self.shown.to_string())]
    }

    pub(super) fn scroll(&mut self, rows: isize) {
        self.scroll = self.scroll.saturating_add_signed(rows);
    }

    fn half_page(&mut self, down: bool) {
        let half = (self.page / 2).max(1);
        self.scroll = if down {
            self.scroll.saturating_add(half)
        } else {
            self.scroll.saturating_sub(half)
        };
    }

    /// What the status bar offers for the open view.
    pub(super) fn hints() -> Vec<(u8, Hint)> {
        vec![(0, Hint::button("Esc", "back", KeyCode::Esc))]
    }

    pub(super) fn render(&mut self, frame: &mut Frame, area: Rect) {
        if matches!(self.report, Report::Reading) {
            match self.reply.try_recv() {
                Ok(mut report) => {
                    view::merge_logs(&mut report);
                    self.report = Report::Ready(Box::new(report));
                }
                Err(oneshot::error::TryRecvError::Closed) => self.report = Report::Failed,
                Err(oneshot::error::TryRecvError::Empty) => {}
            }
        }
        let report = match &self.report {
            Report::Ready(report) => report,
            Report::Reading => {
                return render_note(
                    frame,
                    area,
                    "Reading the event log and roam history\u{2026}",
                );
            }
            Report::Failed => {
                return render_note(
                    frame,
                    area,
                    "The diagnosis did not finish. Esc goes back, and D tries again.",
                );
            }
        };

        let name = report
            .current
            .as_ref()
            .and_then(|current| current.name.clone())
            .unwrap_or_else(|| report.mac.to_string());
        let mut block = block(&format!("Diagnosis \u{00B7} {name}"));
        let inner = block.inner(area).inner(Margin::new(1, 0));
        let view = View::new(report, TimeZone::system());
        let (pinned, scrolled) = arrange(&view, inner);

        let rows = usize::from(scrolled.area.height);
        let total = scrolled.lines.len();
        self.page = rows;
        self.scroll = self.scroll.min(total.saturating_sub(rows));
        if total > rows && rows > 0 {
            let last = self.scroll + rows;
            let position = format!(" {}-{last} of {total} ", self.scroll + 1);
            block = block.title_bottom(
                Line::from(Span::styled(position, theme::key_hint())).right_aligned(),
            );
        }
        frame.render_widget(block, area);
        for part in pinned {
            frame.render_widget(Paragraph::new(part.lines), part.area);
        }
        let visible: Vec<Line> = scrolled
            .lines
            .into_iter()
            .skip(self.scroll)
            .take(rows)
            .collect();
        frame.render_widget(Paragraph::new(visible), scrolled.area);
    }
}

fn block(title: &str) -> Block<'static> {
    Block::default()
        .title(format!(" {title} "))
        .title_style(theme::title_style())
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::border_focused())
}

/// The view before there is a report, or instead of one: a line saying so.
fn render_note(frame: &mut Frame, area: Rect, text: &str) {
    let block = block("Diagnosis");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    render_empty(frame, inner, text);
}

/// Lines and where they go.
struct Part {
    area: Rect,
    lines: Vec<Line<'static>>,
}

fn heading(text: &str) -> Line<'static> {
    Line::from(Span::styled(format!(" {text}"), theme::title_style()))
}

/// Lay the diagnosis out in `area`: the parts that stay put, and the one
/// that scrolls.
///
/// On a wide screen the facts keep the left and only the history scrolls
/// beside them. Everywhere else, and where the facts alone would run off
/// the bottom, it all runs in one column that scrolls as a whole.
fn arrange(view: &View<'_>, area: Rect) -> (Vec<Part>, Part) {
    let verdict = view.verdict(area.width);
    let facts = |width: u16| {
        let mut lines = view.facts(width);
        let unknowns = view.unknowns(width);
        if !unknowns.is_empty() {
            lines.extend([Line::default(), heading("Not known")]);
            lines.extend(unknowns);
        }
        lines
    };

    if area.width >= WIDE {
        let top = u16::try_from(verdict.len() + 1)
            .unwrap_or(u16::MAX)
            .min(area.height);
        let body = Rect {
            y: area.y + top,
            height: area.height - top,
            ..area
        };
        let lines = facts(FACTS_COLUMNS);
        if lines.len() <= usize::from(body.height) {
            let split = FACTS_COLUMNS + GUTTER;
            let left = Rect {
                width: FACTS_COLUMNS,
                ..body
            };
            let right = Rect {
                x: body.x + split,
                width: body.width - split,
                ..body
            };
            let title = Rect {
                height: right.height.min(1),
                ..right
            };
            let history = Rect {
                y: title.bottom(),
                height: right.height - title.height,
                ..right
            };
            let pinned = vec![
                Part {
                    area: Rect {
                        height: top,
                        ..area
                    },
                    lines: verdict,
                },
                Part { area: left, lines },
                Part {
                    area: title,
                    lines: vec![heading(&view.window_heading())],
                },
            ];
            let lines = view.timeline(history.width);
            let scrolled = Part {
                area: history,
                lines,
            };
            return (pinned, scrolled);
        }
    }

    let mut lines = verdict;
    lines.push(Line::default());
    lines.extend(facts(area.width));
    lines.extend([Line::default(), heading(&view.window_heading())]);
    lines.extend(view.timeline(area.width));
    (Vec::new(), Part { area, lines })
}

#[cfg(test)]
mod tests;
