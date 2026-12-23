//! The palette's box: the query, the entries it finds, and their matched
//! characters.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

use super::index::Entry;
use super::score::{Field, Query};
use super::{Palette, Row};
use crate::tui::action::Action;
use crate::tui::table::marker;
use crate::tui::theme;
use crate::tui::widgets::click::{Click, Hint, HitMap};
use crate::tui::widgets::modal::Modal;

/// The box never changes size as the results do, so nothing moves under
/// the eye while typing.
const SIZE: (u16, u16) = (76, 24);
/// Columns the entry's kind takes at the right edge.
const TAG: usize = 8;
const GAP: usize = 2;

impl Palette {
    pub(in crate::tui::app) fn render(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        hits: &mut HitMap<Click>,
    ) {
        let inner = Modal::new("Jump to")
            .footer(&[
                Hint::info("\u{2191}/\u{2193}", "move"),
                Hint::button("Enter", "open", crossterm::event::KeyCode::Enter),
                Hint::button("Esc", "close", crossterm::event::KeyCode::Esc),
            ])
            .draw(frame, area, SIZE, hits);
        self.shown = None;
        if inner.height < 3 {
            return;
        }

        self.render_query(frame, Rect { height: 1, ..inner });
        frame.render_widget(
            Paragraph::new(Span::styled(
                "\u{2500}".repeat(usize::from(inner.width)),
                theme::border_default(),
            )),
            Rect {
                y: inner.y + 1,
                height: 1,
                ..inner
            },
        );

        let list = Rect {
            y: inner.y + 2,
            height: inner.height - 2,
            ..inner
        };
        self.page = usize::from(list.height);
        if self.rows.is_empty() {
            self.render_nothing(frame, list);
            return;
        }
        let first = self.first_row(usize::from(list.height));
        let query = Query::parse(self.input.text());
        for (y, (index, row)) in
            (list.y..list.bottom()).zip(self.rows.iter().enumerate().skip(first))
        {
            let line = Rect {
                y,
                height: 1,
                ..list
            };
            match row {
                Row::Gap => {}
                Row::Heading(text) => frame.render_widget(
                    Paragraph::new(Span::styled(
                        format!("  {text}"),
                        Style::default().fg(theme::text_muted()),
                    )),
                    line,
                ),
                Row::Entry(entry) => {
                    let Some(entry) = self.entries.get(*entry) else {
                        continue;
                    };
                    let target = entry.target.clone();
                    if index == self.cursor {
                        self.shown = Some(target.clone());
                    }
                    hits.push(line, Click::Action(Action::JumpTo(target)));
                    render_entry(frame, line, entry, &query, index == self.cursor);
                }
            }
        }
    }

    fn render_query(&self, frame: &mut Frame, area: Rect) {
        let found = self.found();
        let count = match found {
            _ if self.input.is_empty() => String::new(),
            0 => String::new(),
            1 => "1 match".to_owned(),
            _ => format!("{found} matches"),
        };
        let room = usize::from(area.width).saturating_sub(count.len() + 2 + GAP);
        let mut line = vec![Span::styled("\u{203A} ", theme::key_hint_key())];
        line.extend(self.input.spans(
            room,
            true,
            None,
            Style::default().fg(theme::accent_secondary()),
        ));
        if self.input.is_empty() {
            line.push(Span::styled(
                " A name, IP, MAC, network, SSID, rule, or screen",
                theme::key_hint(),
            ));
        }
        frame.render_widget(Paragraph::new(Line::from(line)), area);
        frame.render_widget(
            Paragraph::new(Span::styled(count, theme::key_hint())).right_aligned(),
            area,
        );
    }

    fn render_nothing(&self, frame: &mut Frame, area: Rect) {
        let why = if self.loaded {
            "Nothing matches."
        } else {
            "Nothing matches yet: the network is still loading."
        };
        frame.render_widget(
            Paragraph::new(Span::styled(format!("  {why}"), theme::key_hint())),
            area,
        );
    }

    /// The first row to draw so the cursor stays in view, scrolling only
    /// as far as it has to from where the last frame was.
    fn first_row(&mut self, height: usize) -> usize {
        let mut first = self.offset.min(self.rows.len().saturating_sub(height));
        if self.cursor < first {
            first = self.cursor;
        } else if self.cursor >= first + height {
            first = self.cursor + 1 - height;
        }
        // The heading over the first entry comes back with it.
        if self.rows[..self.cursor.min(self.rows.len())]
            .iter()
            .all(|row| !matches!(row, Row::Entry(_)))
        {
            first = 0;
        }
        self.offset = first;
        first
    }
}

/// One entry: its name, the facts about it, and its kind at the right
/// edge. In a group whose heading says the kind, the key that leads to the
/// same place takes that edge instead.
fn render_entry(frame: &mut Frame, area: Rect, entry: &Entry, query: &Query, selected: bool) {
    if selected {
        // The band reaches a cell past the text on both sides.
        let band = Rect {
            x: area.x.saturating_sub(1),
            width: area.width.saturating_add(2),
            ..area
        };
        frame.render_widget(
            Block::default().style(theme::table_selected()),
            band.intersection(frame.area()),
        );
    }
    let base = theme::row_style(selected);
    let name = if selected {
        theme::row_name(true)
    } else {
        Style::default().fg(theme::text_primary())
    };
    let room = usize::from(area.width).saturating_sub(2 + 2 * GAP + TAG);
    let label_room = room * 9 / 20;

    let mut line = vec![marker(selected), Span::raw(" ")];
    let used = push_marked(&mut line, &entry.label, query, label_room, name);
    let key = Span::styled(entry.key.clone(), theme::key_hint_key());
    let headed = query.is_empty() && entry.under_heading();
    if !headed {
        let facts = shown_facts(entry, query);
        // The facts line up in a column. One too long for it, such as an
        // IPv6 address, starts as far left as the name lets it.
        let longest = facts.first().map_or(0, |fact| columns(fact.shown()));
        let start = label_room.min(room.saturating_sub(longest)).max(used);
        line.push(Span::raw(" ".repeat(start - used + GAP)));
        if entry.key.is_empty() {
            push_facts(&mut line, &facts, query, room - start, base);
        } else {
            line.push(key.clone());
        }
    }
    frame.render_widget(Paragraph::new(Line::from(line)), area);

    let edge = if headed {
        key
    } else {
        Span::styled(
            entry.target.tag(),
            Style::default().fg(if selected {
                theme::text_secondary()
            } else {
                theme::text_muted()
            }),
        )
    };
    frame.render_widget(Paragraph::new(edge).right_aligned(), area);
}

fn columns(text: &str) -> usize {
    Span::raw(text).width()
}

/// Append `facts` in at most `room` columns. The first is cut to fit; one
/// after it shows whole or not at all.
fn push_facts(
    line: &mut Vec<Span<'static>>,
    facts: &[&Field],
    query: &Query,
    room: usize,
    style: Style,
) {
    let mut left = room;
    for (index, fact) in facts.iter().enumerate() {
        let gap = if index == 0 { 0 } else { GAP };
        if index > 0 && gap + columns(fact.shown()) > left {
            break;
        }
        line.push(Span::raw(" ".repeat(gap)));
        left -= gap + push_marked(line, fact, query, left - gap, style);
    }
}

/// The facts an entry's line shows: the first two, after any the query
/// matched, so a match is never on something out of sight.
fn shown_facts<'a>(entry: &'a Entry, query: &Query) -> Vec<&'a Field> {
    let mut facts: Vec<&Field> = entry.facts.iter().collect();
    facts.sort_by_key(|fact| query.marks(fact).is_empty());
    facts.truncate(2);
    facts
}

/// Append `field` in at most `width` columns, its matched characters
/// picked out, and return the columns it took.
fn push_marked(
    line: &mut Vec<Span<'static>>,
    field: &Field,
    query: &Query,
    width: usize,
    style: Style,
) -> usize {
    let marks = query.marks(field);
    let hit = style
        .fg(theme::accent_secondary())
        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
    let whole = columns(field.shown()) <= width;
    let budget = if whole {
        width
    } else {
        width.saturating_sub(1)
    };

    let mut taken = 0;
    let mut run = String::new();
    let mut run_marked = false;
    let mut flush = |run: &mut String, marked: bool| {
        if !run.is_empty() {
            line.push(Span::styled(
                std::mem::take(run),
                if marked { hit } else { style },
            ));
        }
    };
    for (at, ch) in field.shown().chars().enumerate() {
        let wide = columns(ch.encode_utf8(&mut [0; 4]));
        if taken + wide > budget {
            break;
        }
        taken += wide;
        let marked = marks.binary_search(&at).is_ok();
        if marked != run_marked {
            flush(&mut run, run_marked);
            run_marked = marked;
        }
        run.push(ch);
    }
    flush(&mut run, run_marked);
    if !whole && width > 0 {
        line.push(Span::styled("\u{2026}", style));
        taken += 1;
    }
    taken
}
