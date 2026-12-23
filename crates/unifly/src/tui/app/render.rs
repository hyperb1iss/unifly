use std::time::{Duration, Instant};

use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::focus::Overlay;
use super::{App, ConnectionStatus};
use crate::tui::action::Action;
use crate::tui::screen::ScreenId;
use crate::tui::theme;
use crate::tui::widgets::click::{self, Click, ClickLine, Hint, HitMap};

/// Columns the sponsor button takes: ` ♥ Sponsor `.
const DONATE_WIDTH: u16 = 11;

/// Terminal width from which the sponsor button shows.
const DONATE_FROM: u16 = 100;
/// Narrowest terminal whose status bar names the palette's key.
const JUMP_FROM: u16 = 80;

/// Columns kept clear between the status bar's left and right groups.
const STATUS_GAP: u16 = 2;

fn age_label(age: Duration) -> String {
    match age.as_secs() {
        seconds if seconds < 60 => format!("{seconds}s"),
        seconds => crate::tui::widgets::bytes_fmt::fmt_uptime(seconds),
    }
}

impl App {
    /// Render the full application frame.
    ///
    /// Takes `&mut self` so we can tick the tachyonfx [`EffectStack`] once
    /// per frame. The effect stack is applied as buffer post-processing
    /// after screens + tabs + status bar render, but before overlay chrome
    /// (notifications, dialogs, help, about) — matching chromacat's layering
    /// and ensuring effects animate primary content without obscuring
    /// transient UI.
    pub(super) fn render(&mut self, frame: &mut Frame) {
        self.render_layers(frame);
        self.shown.drawing(frame.buffer_mut());
    }

    fn render_layers(&mut self, frame: &mut Frame) {
        let now = Instant::now();
        self.last_frame = now;

        let area = frame.area();
        self.hits.clear();
        frame.buffer_mut().set_style(area, theme::base_style());

        // Setup and Settings draw the whole frame, with no tab or status
        // bar. Toasts and dialogs still go over them: what they report (a
        // keyring fallback, a failed save) has to be seen, and what they
        // ask has to be answered.
        if self.fills_frame() {
            if let Some(screen) = self.screens.get(&self.active_screen) {
                screen.render(frame, area);
            }
            if self.effects_enabled && self.effects.is_active() {
                self.effects.process(now, frame.buffer_mut(), area);
            }
            self.render_toasts(frame, area);
            self.render_overlays(frame, area, area);
            return;
        }

        let layout = Layout::vertical([
            Constraint::Min(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(area);

        let content_area = layout[0];
        let tab_area = layout[1];
        let status_area = layout[2];

        if let Some(panel) = &mut self.diagnosis {
            panel.render(frame, content_area);
        } else if let Some(screen) = self.screens.get(&self.active_screen) {
            screen.render(frame, content_area);
        }

        self.render_tab_bar(frame, tab_area);
        self.render_status_bar(frame, status_area);

        // Search holds the input, as it does for keys: only its own
        // status-bar buttons stay live. A screen taking typed input holds
        // the chrome the same way, so a tap cannot switch screens or type
        // a status-bar key into a form field.
        if self.search_active {
            self.hits.push(content_area.union(tab_area), Click::Absorb);
        } else if self.active_screen_captures_input() {
            self.hits.push(tab_area.union(status_area), Click::Absorb);
        }

        if self.effects_enabled && self.effects.is_active() {
            self.effects.process(now, frame.buffer_mut(), area);
        }

        self.render_toasts(frame, content_area);

        self.render_overlays(frame, area, content_area);
    }

    /// Whether the active screen takes the whole frame, chrome and all.
    pub(super) fn fills_frame(&self) -> bool {
        self.active_screen == ScreenId::Setup || self.active_screen == ScreenId::Settings
    }

    /// Draw what is open over the screen, centered in `content`: the frame
    /// without its tab and status bars, which stay whole under it. What
    /// needs more rows than that has the whole `area`.
    fn render_overlays(&mut self, frame: &mut Frame, area: Rect, content: Rect) {
        match &mut self.overlay {
            Some(Overlay::Confirm(confirm)) => {
                confirm.render(
                    frame,
                    (area, content),
                    &mut self.overlay_scroll,
                    &mut self.hits,
                );
            }
            Some(Overlay::Prompt(prompt)) => prompt.render(frame, (area, content), &mut self.hits),
            Some(Overlay::Palette(palette)) => palette.render(frame, content, &mut self.hits),
            Some(Overlay::Theme(picker)) => picker.render(frame, content, &mut self.hits),
            Some(Overlay::Help) => self.render_help_overlay(frame, area, content),
            Some(Overlay::Notices) => self.render_notices_overlay(frame, content),
            Some(Overlay::About) => Self::render_about_overlay(frame, content, &mut self.hits),
            None => {}
        }
    }

    /// Render the bottom tab bar showing all primary screens, and keep
    /// where each tab landed so a click can switch to it.
    fn render_tab_bar(&mut self, frame: &mut Frame, area: Rect) {
        let line = self.tab_strip(area.width).draw(area, &mut self.hits);
        frame.render_widget(Paragraph::new(line), area);
    }

    /// The tab bar in the roomiest style that fits `width`: full labels
    /// before short ones, padded tabs before tight ones. A clipped tab
    /// could be neither read nor clicked.
    fn tab_strip(&self, width: u16) -> ClickLine<'static, Click> {
        [(false, true), (false, false), (true, true)]
            .into_iter()
            .map(|(compact, padded)| self.tab_strip_styled(compact, padded))
            .find(|strip| strip.width() <= usize::from(width))
            .unwrap_or_else(|| self.tab_strip_styled(true, false))
    }

    /// The tab bar's spans. Each tab owns the padding around its title, so
    /// only the one-column dividers fall between click targets.
    fn tab_strip_styled(&self, compact: bool, padded: bool) -> ClickLine<'static, Click> {
        let mut strip = ClickLine::default();
        for (index, &id) in ScreenId::ALL.iter().enumerate() {
            if index > 0 {
                strip.push_gap(Span::styled(" ", theme::key_hint()));
            }
            let style = if id == self.active_screen {
                Style::default()
                    .fg(theme::accent_primary())
                    .bg(theme::bg_highlight())
                    .add_modifier(Modifier::BOLD)
            } else {
                theme::tab_inactive()
            };
            let label = if compact {
                id.label_short()
            } else {
                id.label()
            };
            let target = Click::Action(Action::SwitchScreen(id));
            if padded {
                strip.push(target.clone(), Span::raw(" "));
            }
            strip.push(
                target.clone(),
                Span::styled(format!(" {} {} ", id.number(), label), style),
            );
            if padded {
                strip.push(target, Span::raw(" "));
            }
        }
        strip
    }

    /// The status bar while search has the keyboard: the query, and the
    /// two keys that end it against the right edge, where typing does not
    /// move them.
    fn render_search_bar(&mut self, frame: &mut Frame, area: Rect) {
        let mut keys = ClickLine::default();
        keys.push_hints(
            &[
                Hint::button("Esc", "clear", KeyCode::Esc),
                Hint::button("Enter", "done", KeyCode::Enter),
            ],
            theme::key_hint_key(),
            theme::key_hint(),
        );
        let keys_width = u16::try_from(keys.width()).unwrap_or(u16::MAX);
        let keys_area = Rect {
            x: area.right().saturating_sub(keys_width.saturating_add(1)),
            width: keys_width,
            ..area
        }
        .intersection(area);

        let mut line = vec![Span::styled(" / ", theme::key_hint_key())];
        // The query takes what the hints leave, scrolling under the
        // cursor when it is longer.
        let room = usize::from(keys_area.x.saturating_sub(area.x)).saturating_sub(3 + 2);
        line.extend(self.search_input.spans(
            room.max(8),
            true,
            None,
            Style::default().fg(theme::accent_secondary()),
        ));
        frame.render_widget(Paragraph::new(Line::from(line)), area);
        frame.render_widget(
            Paragraph::new(keys.draw(keys_area, &mut self.hits)),
            keys_area,
        );
    }

    /// An optional endpoint can fail while every other panel keeps updating.
    /// Show the oldest retained collection on the affected screen.
    fn retained_data(&self) -> Option<(&'static str, Duration)> {
        let store = self.controller.as_ref()?.store();
        match self.connection_status {
            ConnectionStatus::Reconnecting { .. } => {
                Some(("data", Duration::try_from(store.data_age()?).ok()?))
            }
            ConnectionStatus::Connected => match self.active_screen {
                ScreenId::Firewall => {
                    let ages = store.retained_ages();
                    [
                        ("policies", ages.firewall_policies),
                        ("zones", ages.firewall_zones),
                        ("ACLs", ages.acl_rules),
                        ("NAT", ages.nat_policies),
                    ]
                    .into_iter()
                    .filter_map(|(name, age)| Some((name, age?)))
                    .max_by_key(|(_, age)| *age)
                }
                ScreenId::Events => Some(("history", store.retained_ages().events?)),
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) fn retained_age_needs_redraw(&self) -> bool {
        self.last_frame.elapsed() >= Duration::from_secs(1) && self.retained_data().is_some()
    }

    /// The connection state as the status bar words it.
    fn connection_indicator(&self) -> Span<'static> {
        if let Some((collection, age)) = self.retained_data() {
            let state = if self.connection_status == ConnectionStatus::Connected {
                "stale"
            } else {
                "reconnecting"
            };
            return Span::styled(
                format!("◐ {state} {collection} {} old", age_label(age)),
                Style::default().fg(theme::warning()),
            );
        }
        match self.connection_status {
            ConnectionStatus::Connected => {
                Span::styled("● connected", Style::default().fg(theme::success()))
            }
            ConnectionStatus::Disconnected => {
                Span::styled("○ disconnected", Style::default().fg(theme::error()))
            }
            ConnectionStatus::Reconnecting { attempt } => {
                let label = if attempt > 1 {
                    format!("◐ reconnecting (attempt {attempt})")
                } else {
                    "◐ reconnecting".to_string()
                };
                Span::styled(label, Style::default().fg(theme::warning()))
            }
            ConnectionStatus::Connecting => {
                Span::styled("◐ connecting", Style::default().fg(theme::warning()))
            }
        }
    }

    /// Render the bottom status bar with connection status and key hints.
    fn render_status_bar(&mut self, frame: &mut Frame, area: Rect) {
        if self.search_active {
            self.render_search_bar(frame, area);
            return;
        }

        let connection_indicator = self.connection_indicator();

        // App-wide keys sit against the right edge, ahead of the sponsor
        // button, so they stay put while the screen's actions change.
        let mut global = ClickLine::default();
        global.push_hints(
            &self.status_hints(area.width),
            theme::key_hint_key(),
            theme::key_hint(),
        );
        let global_width = u16::try_from(global.width()).unwrap_or(u16::MAX);
        let indicator_width = u16::try_from(connection_indicator.width()).unwrap_or(u16::MAX);
        let divider = Span::styled(" \u{2502} ", Style::default().fg(theme::border_unfocused()));
        let divider_width = u16::try_from(divider.width()).unwrap_or(u16::MAX);
        // Where the right group lands and what that leaves the screen's
        // actions, with or without the sponsor button in the corner.
        let place = |donate: bool| {
            let right_edge = area
                .width
                .saturating_sub(if donate { DONATE_WIDTH } else { 0 });
            let global_x = (1 + indicator_width + STATUS_GAP + global_width < right_edge)
                .then(|| right_edge - 1 - global_width);
            let left_room = global_x.unwrap_or(right_edge);
            let hint_room =
                left_room.saturating_sub(1 + indicator_width + divider_width + STATUS_GAP);
            (global_x, left_room, hint_room)
        };

        // What the screen can do with its selection takes the middle, as
        // many actions as fit. The sponsor button takes the corner only
        // on a terminal wide enough to hold a screen's main actions beside
        // it. The width decides, not what the actions are, so the keys at
        // the right never shift as the selection or the screen changes.
        let mut offered = if self.diagnosis.is_some() {
            super::diagnosis::Panel::hints()
        } else {
            self.screens
                .get(&self.active_screen)
                .map(|screen| screen.hints())
                .unwrap_or_default()
        };
        // The button copies what was selected when it was drawn.
        if !self.active_screen_captures_input()
            && let Some(first) = self.copyable().into_iter().next()
        {
            offered.push((u8::MAX, Hint::action("y", "copy", Action::Copy(first))));
        }
        let donate = self.show_donate && area.width >= DONATE_FROM;
        let (global_x, left_room, hint_room) = place(donate);
        let context = click::fit_hints(offered, hint_room);
        let global_area = global_x.map(|x| Rect {
            x: area.x + x,
            width: global_width,
            ..area
        });
        let mut actions = ClickLine::default();
        if !context.is_empty() {
            actions.push_gap(divider);
            actions.push_hints(&context, theme::key_hint_key(), theme::key_hint());
        }

        let mut line = ClickLine::default();
        line.push_gap(Span::raw(" "));
        line.push_gap(connection_indicator);
        if matches!(self.connection_status, ConnectionStatus::Disconnected)
            && let Some(reason) = &self.connection_error
        {
            // The reason is best-effort context: it takes only the room
            // the actions leave, and is dropped when that is too little.
            let fixed = line.width() + actions.width() + 3 + usize::from(STATUS_GAP);
            let budget = usize::from(left_room).saturating_sub(fixed);
            if budget >= 12 {
                let short: String = reason.chars().take(budget).collect();
                line.push_gap(Span::styled(
                    format!(" ({short})"),
                    Style::default().fg(theme::error()),
                ));
            }
        }
        line.append(actions);
        let line = line.draw(area, &mut self.hits);
        frame.render_widget(Paragraph::new(line), area);

        if let Some(global_area) = global_area {
            let line = global.draw(global_area, &mut self.hits);
            frame.render_widget(Paragraph::new(line), global_area);
        }

        if donate {
            Self::render_donate_button(frame, area, &mut self.hits);
        }
    }

    /// The app-wide buttons at the right of the status bar: only the ones
    /// a newcomer needs to find the rest, since the help overlay lists
    /// every key. They dispatch their action directly: as keys they would
    /// reach the screen first, which may use the same letter.
    fn status_hints(&self, width: u16) -> Vec<Hint> {
        let retry = (self.connection_status == ConnectionStatus::Disconnected)
            .then(|| Hint::action("^r", "retry", Action::RetryConnect));
        let search = self
            .active_screen_searches()
            .then(|| Hint::action("/", "search", Action::OpenSearch));
        // On a narrower bar its room goes to the screen's own actions.
        let jump = (width >= JUMP_FROM).then(|| Hint::action("^k", "jump", Action::TogglePalette));
        // A form has the keyboard: `?`, `,`, and `q` type into its field,
        // so the bar offers only what still works.
        if self.active_screen_captures_input() {
            vec![Hint::info("F1", "help"), Hint::info("^c", "quit")]
        } else {
            [
                search,
                retry,
                jump,
                Some(Hint::action("?", "help", Action::ToggleHelp)),
            ]
            .into_iter()
            .flatten()
            .collect()
        }
    }

    /// Render a clickable sponsor button at the right edge of the status bar.
    fn render_donate_button(frame: &mut Frame, area: Rect, hits: &mut HitMap<Click>) {
        let x = area.x + area.width.saturating_sub(DONATE_WIDTH);
        let button_rect = Rect::new(x, area.y, DONATE_WIDTH, 1).intersection(area);
        hits.push(button_rect, Click::Action(Action::OpenDonate));

        let line = Line::from(vec![
            Span::styled(
                " ♥ ",
                Style::default()
                    .fg(theme::accent_primary())
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("Sponsor ", Style::default().fg(theme::text_muted())),
        ]);
        frame.render_widget(Paragraph::new(line), button_rect);
    }
}
