use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;

use unifly_api::model::Voucher;

use crate::tui::screens::devices::grid::local_time;
use crate::tui::screens::networks::NetworksScreen;
use crate::tui::screens::networks::list::Cursor;
use crate::tui::screens::networks::render::{name_cell, stepped_back};
use crate::tui::screens::networks::state::format_lease_time;
use crate::tui::table::{Sheet, known};
use crate::tui::theme;
use crate::tui::widgets::detail_grid::{DetailGrid, NONE};

use super::{Standing, away};

/// What a guest may move, in the units people buy data in.
pub(super) fn data_size(megabytes: u64) -> String {
    if megabytes.is_multiple_of(1_024) {
        format!("{} GB", megabytes / 1_024)
    } else {
        format!("{megabytes} MB")
    }
}

pub(super) fn speed(kbps: u64) -> String {
    match u32::try_from(kbps) {
        Ok(kbps) if kbps >= 1_000 => format!("{} Mbps", f64::from(kbps) / 1_000.0),
        _ => format!("{kbps} Kbps"),
    }
}

fn color(standing: Standing) -> Color {
    match standing {
        Standing::Unused => theme::success(),
        Standing::InUse => theme::accent_secondary(),
        Standing::Full => theme::text_secondary(),
        Standing::Expired => theme::text_muted(),
    }
}

fn time_limit(voucher: &Voucher) -> Option<String> {
    voucher
        .time_limit_minutes
        .map(|minutes| format_lease_time(u64::from(minutes) * 60))
}

impl NetworksScreen {
    pub(in crate::tui::screens::networks) fn render_voucher_table(
        &self,
        frame: &mut Frame,
        area: Rect,
    ) {
        let rows = self.vouchers.rows();
        let selected = self.vouchers.selected_index();
        // A code that has run out lets nobody in, so its row steps back.
        let cell = |index: usize, line: Line<'static>| stepped_back(!rows[index].expired, line);

        let mut sheet = Sheet::new(rows.len(), Some(selected));
        sheet
            .column(" Code", |index| {
                let voucher = &rows[index];
                name_cell(index == selected, !voucher.expired, voucher.code.as_str())
            })
            .at_least(11);
        sheet
            .column("Note", |index| cell(index, known(rows[index].name.clone())))
            .max(40)
            .shrink_to(10);
        sheet
            .column("Status", |index| {
                let standing = Standing::of(&rows[index]);
                Line::styled(standing.label(), color(standing))
            })
            .at_least(7);
        sheet
            .column("Guests", |index| {
                let voucher = &rows[index];
                let count = voucher.authorized_guest_count;
                let limit = voucher.authorized_guest_limit;
                let used = count.map(|count| match limit {
                    Some(limit) => format!("{count}/{limit}"),
                    None => count.to_string(),
                });
                cell(index, known(used))
            })
            .number();
        sheet
            .column("Time", |index| cell(index, known(time_limit(&rows[index]))))
            .number();
        sheet
            .column("Expires", |index| {
                cell(index, known(rows[index].expires_at.map(away)))
            })
            .at_least(10);
        sheet
            .column("Data", |index| {
                cell(index, known(rows[index].data_usage_limit_mb.map(data_size)))
            })
            .rank(1)
            .number();
        sheet
            .column("Created", |index| {
                cell(index, known(rows[index].created_at.map(local_time)))
            })
            .rank(2);
        self.draw_sheet(frame, area, &self.vouchers, sheet);
    }

    /// Everything known about a voucher, with its code on a line of its
    /// own so that a double click takes all of it and nothing else.
    pub(in crate::tui::screens::networks) fn voucher_detail(
        voucher: &Voucher,
        width: u16,
    ) -> (String, Vec<Line<'static>>) {
        let value = Style::default().fg(theme::accent_secondary());
        let muted = Style::default().fg(theme::text_muted());
        let mut grid = DetailGrid::default();
        let standing = Standing::of(voucher);
        let code = Style::default()
            .fg(if standing == Standing::Expired {
                theme::text_muted()
            } else {
                theme::accent_primary()
            })
            .add_modifier(Modifier::BOLD);
        grid.wide("Code", voucher.code.as_str(), code);
        let status = match standing {
            Standing::Unused => "Unused",
            Standing::InUse => "In use",
            Standing::Full => "Full",
            Standing::Expired => "Expired",
        };
        grid.field("Status", status, Style::default().fg(color(standing)));
        let count = voucher
            .authorized_guest_count
            .map_or_else(|| NONE.to_owned(), |count| count.to_string());
        let guests = match voucher.authorized_guest_limit {
            Some(limit) => format!("{count} of {limit}"),
            None => format!("{count}, no limit"),
        };
        grid.field("Guests", guests, value);
        if let Some(limit) = time_limit(voucher) {
            grid.field("Time limit", limit, value);
        }
        match (voucher.activated_at, voucher.expires_at) {
            (None, None) => {
                grid.wide("Starts", "when the first guest uses it", muted);
            }
            (started, expires) => {
                if let Some(started) = started {
                    grid.field("Started", local_time(started), value);
                }
                if let Some(expires) = expires {
                    let label = if voucher.expired {
                        "Expired"
                    } else {
                        "Expires"
                    };
                    grid.field(
                        label,
                        format!("{} ({})", local_time(expires), away(expires)),
                        value,
                    );
                }
            }
        }
        if let Some(created) = voucher.created_at {
            grid.field("Created", local_time(created), value);
        }
        // The API leaves a limit out where there is none.
        let limits = [
            ("Data limit", voucher.data_usage_limit_mb.map(data_size)),
            ("Download", voucher.rx_rate_limit_kbps.map(speed)),
            ("Upload", voucher.tx_rate_limit_kbps.map(speed)),
        ];
        for (label, limit) in limits {
            match limit {
                Some(limit) => grid.field(label, limit, value),
                None => grid.field(label, "No limit", muted),
            };
        }
        let title = voucher
            .name
            .clone()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Voucher".to_owned());
        (title, grid.lines(width))
    }
}
