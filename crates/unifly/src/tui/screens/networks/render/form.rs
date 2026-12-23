use crossterm::event::KeyCode;
use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::tui::screens::networks::form::{FieldValue, FieldView, Form};
use crate::tui::theme;
use crate::tui::widgets::click::{self, Click, Hint, HitMap};
use crate::tui::widgets::modal::Modal;
use crate::tui::widgets::wrap::wrap_clamped;

/// Columns the form takes when the screen has them.
const FORM_WIDTH: u16 = 66;
/// Columns for a field's label, a nested field's indent included.
const LABEL_WIDTH: usize = 17;
/// Columns left of the label: the focus arrow and the changed mark.
const MARKER_WIDTH: usize = 2;
/// Rows a failure the controller reported may wrap to.
const ERROR_ROWS: usize = 3;

/// One row of the form's body.
enum FormRow {
    /// A field, by its position in the form.
    Field(usize),
    /// The reason the field above cannot be saved.
    Error(String),
    Gap,
}

/// The form's body rows: its fields in order, a gap before each group
/// when `roomy`, and the validation error under the field it is about.
fn body_rows(
    fields: &[FieldView<'_>],
    problem: Option<(Option<usize>, &str)>,
    text_width: usize,
    roomy: bool,
) -> Vec<FormRow> {
    let mut rows = Vec::new();
    for (index, field) in fields.iter().enumerate() {
        if roomy && field.starts_group {
            rows.push(FormRow::Gap);
        }
        rows.push(FormRow::Field(index));
        if let Some((_, message)) = problem.filter(|(at, _)| *at == Some(index)) {
            rows.extend(
                wrap_clamped(message, text_width, ERROR_ROWS)
                    .into_iter()
                    .map(FormRow::Error),
            );
        }
    }
    rows
}

/// The lines under the fields: that a save is running, or why the
/// controller refused one.
fn status_lines(form: &dyn Form, text_width: usize) -> Vec<Line<'static>> {
    if form.is_saving() {
        return vec![Line::from(Span::styled(
            "  Saving\u{2026}",
            Style::default()
                .fg(theme::accent_primary())
                .add_modifier(Modifier::BOLD),
        ))];
    }
    let Some((None, message)) = form.problem() else {
        return Vec::new();
    };
    wrap_clamped(message, text_width, ERROR_ROWS)
        .into_iter()
        .enumerate()
        .map(|(index, line)| {
            let lead = if index == 0 { "  \u{2717} " } else { "    " };
            Line::from(Span::styled(
                format!("{lead}{line}"),
                Style::default().fg(theme::error()),
            ))
        })
        .collect()
}

fn field_line(field: &FieldView<'_>, focused: bool, failed: bool, width: usize) -> Line<'static> {
    let label_style = if failed {
        Style::default()
            .fg(theme::error())
            .add_modifier(Modifier::BOLD)
    } else if focused {
        Style::default()
            .fg(theme::warning())
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme::text_secondary())
    };
    let marker = format!(
        "{}{}",
        if focused { "\u{25B8}" } else { " " },
        if field.changed { "\u{2022}" } else { " " }
    );
    let indent = if field.under.is_some() { "  " } else { "" };
    let label = format!("{indent}{}", field.label);
    let mut spans = vec![
        Span::styled(marker, label_style),
        Span::styled(format!("{label:<LABEL_WIDTH$}"), label_style),
    ];

    let muted = Style::default().fg(theme::text_muted());
    let plain = Style::default().fg(theme::accent_secondary());
    let note = field.note.as_ref().map(|note| format!("  {note}"));
    match &field.value {
        FieldValue::Switch(on) => {
            let (glyph, style) = if *on {
                ("\u{25CF} on", Style::default().fg(theme::success()))
            } else {
                ("\u{25CB} off", muted)
            };
            spans.push(Span::styled(glyph, style));
        }
        FieldValue::Choice(value) => {
            let arrows = if focused { label_style } else { muted };
            spans.push(Span::styled("\u{2039} ", arrows));
            spans.push(Span::styled(*value, plain.add_modifier(Modifier::BOLD)));
            spans.push(Span::styled(" \u{203A}", arrows));
        }
        FieldValue::Text { input, placeholder } => {
            let note_width = note.as_ref().map_or(0, |note| note.chars().count());
            let room = width
                .saturating_sub(MARKER_WIDTH + LABEL_WIDTH + note_width)
                .max(1);
            if input.is_empty() && !focused {
                spans.push(Span::styled(*placeholder, muted));
            } else {
                let style = if field.under == Some(false) {
                    muted
                } else {
                    plain
                };
                spans.extend(input.spans(room, focused, None, style));
            }
        }
    }
    if let Some(note) = note {
        spans.push(Span::styled(note, muted));
    }
    Line::from(spans)
}

/// The form's own keys. It holds the keyboard, so the status bar has none
/// for it; moving between fields is in the help overlay.
fn keys(form: &dyn Form, focused: Option<&FieldView<'_>>) -> Vec<Hint> {
    // Nothing takes a key back from the controller.
    if form.is_saving() {
        return Vec::new();
    }
    // Space only acts on a field that takes no typing; on a text field it
    // types a space, so its button shows only where it does something.
    let change = match focused.map(|field| &field.value) {
        Some(FieldValue::Switch(_)) => Some(Hint::button("Space", "toggle", click::char_key(' '))),
        Some(FieldValue::Choice(_)) => {
            Some(Hint::button("\u{2190}/\u{2192}", "change", KeyCode::Right))
        }
        _ => None,
    };
    change
        .into_iter()
        .chain([
            Hint::button("Enter", form.submit_label(), KeyCode::Enter),
            Hint::button("Esc", "cancel", KeyCode::Esc),
        ])
        .collect()
}

pub(super) fn render_form(
    frame: &mut Frame,
    area: Rect,
    form: &dyn Form,
    hits: &mut HitMap<Click>,
) {
    let width = FORM_WIDTH.min(area.width.saturating_sub(2));
    let text_width = usize::from(width.saturating_sub(8)).max(1);
    let fields = form.view();
    let problem = form.problem();
    let status = status_lines(form, text_width);
    let height_with = |rows: &[FormRow], air: u16| {
        u16::try_from(rows.len() + status.len() + 2 * usize::from(air) + 2).unwrap_or(u16::MAX)
    };

    // Short terminals drop the gaps between groups, and the air around the
    // fields, before they scroll.
    let roomy = body_rows(&fields, problem, text_width, true);
    let (rows, air) = if height_with(&roomy, 1) <= area.height.saturating_sub(2) {
        (roomy, 1)
    } else {
        (body_rows(&fields, problem, text_width, false), 0)
    };
    let inner = Modal::new(&form.title())
        .keep_open()
        .footer(&keys(form, fields.get(form.focus())))
        .draw(frame, area, (width, height_with(&rows, air)), hits);
    let inner = inner.inner(Margin::new(0, air));

    // The status under the fields always shows; the fields scroll in what
    // is left, keeping the focused one and its error in view.
    let body_height = usize::from(inner.height).saturating_sub(status.len());
    let focus_row = rows
        .iter()
        .position(|row| matches!(row, FormRow::Field(index) if *index == form.focus()))
        .unwrap_or(0);
    let focus_end = rows
        .iter()
        .skip(focus_row + 1)
        .take_while(|row| matches!(row, FormRow::Error(_)))
        .count()
        + focus_row
        + 1;
    let first = focus_end.saturating_sub(body_height).min(focus_row);

    let mut lines = Vec::new();
    for row in rows.iter().skip(first).take(body_height) {
        let line = match row {
            FormRow::Gap => Line::from(""),
            FormRow::Error(text) => Line::from(Span::styled(
                format!("    {text}"),
                Style::default().fg(theme::error()),
            )),
            FormRow::Field(index) => {
                hits.push(click::paragraph_row(inner, lines.len()), Click::Row(*index));
                let focused = form.focus() == *index && !form.is_saving();
                let failed = problem.is_some_and(|(at, _)| at == Some(*index));
                fields.get(*index).map_or_else(
                    || Line::from(""),
                    |field| field_line(field, focused, failed, usize::from(inner.width)),
                )
            }
        };
        lines.push(line);
    }
    lines.extend(status);
    frame.render_widget(Paragraph::new(lines), inner);
}
