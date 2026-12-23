//! The Vouchers sub-tab: the codes that let guests onto the hotspot, how
//! much of each is used, a form for making more, and a delete.

pub(super) mod form;
mod render;

use crossterm::event::KeyCode;
use jiff::Timestamp;
use unifly_api::EntityId;
use unifly_api::model::Voucher;

use crate::tui::action::{Action, ConfirmRequest, Notification, ServiceWrite};
use crate::tui::copy::Copyable;
use crate::tui::widgets::bytes_fmt::fmt_uptime;
use crate::tui::widgets::click::{self, Hint};

use super::NetworksScreen;
use super::form::OpenForm;
use super::list::Listed;

use self::form::VoucherForm;

/// Whether a code still lets anyone in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// Its time starts with the first guest.
    Unused,
    /// Guests are on it, and it takes more.
    InUse,
    /// As many guests are on it as it takes.
    Full,
    Expired,
}

impl Standing {
    fn of(voucher: &Voucher) -> Self {
        let guests = voucher.authorized_guest_count.unwrap_or(0);
        if voucher.expired {
            Self::Expired
        } else if voucher
            .authorized_guest_limit
            .is_some_and(|limit| guests >= limit)
        {
            Self::Full
        } else if guests > 0 || voucher.activated_at.is_some() {
            Self::InUse
        } else {
            Self::Unused
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Unused => "unused",
            Self::InUse => "in use",
            Self::Full => "full",
            Self::Expired => "expired",
        }
    }
}

/// How long until `time`, or since it passed, such as `in 5h 58m`.
fn away(time: Timestamp) -> String {
    let secs = time.duration_since(Timestamp::now()).as_secs();
    let apart = fmt_uptime(secs.unsigned_abs());
    match secs {
        -59..=59 => "now".to_owned(),
        60.. => format!("in {apart}"),
        _ => format!("{apart} ago"),
    }
}

/// The code for a guest, then the ID the CLI takes.
pub(super) fn copyable(voucher: &Voucher) -> Vec<Copyable> {
    vec![Copyable::voucher_code(voucher), Copyable::id(&voucher.id)]
}

fn guests(count: u32) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} guest{plural}")
}

impl Listed for Voucher {
    fn id(&self) -> &EntityId {
        &self.id
    }

    fn matches(&self, query: &str) -> bool {
        // A code read off a slip of paper may come with its halves apart.
        let digits: String = query
            .chars()
            .filter(|ch| !matches!(ch, ' ' | '-'))
            .collect();
        (!digits.is_empty() && self.code.contains(&digits))
            || self
                .name
                .as_ref()
                .is_some_and(|name| name.to_lowercase().contains(query))
            || Standing::of(self).label() == query
    }
}

impl NetworksScreen {
    /// Whether the controller can be asked for vouchers. One on screen
    /// proves it, whatever the access report says.
    fn vouchers_reachable(&self) -> Option<bool> {
        if !self.vouchers.all().is_empty() {
            return Some(true);
        }
        self.access.map(|access| access.integration)
    }

    pub(super) fn handle_voucher_key(&mut self, key: KeyCode) -> Option<Action> {
        match key {
            KeyCode::Char('c') => {
                if self.vouchers_reachable() == Some(false) {
                    return Some(Action::Notify(Notification::warning(
                        "Creating vouchers needs the Integration API: add an API key to this \
                         profile",
                    )));
                }
                self.form = Some(OpenForm::Vouchers(VoucherForm::new()));
                None
            }
            KeyCode::Char('D') => self.confirm_voucher_delete(),
            _ => None,
        }
    }

    fn confirm_voucher_delete(&self) -> Option<Action> {
        let voucher = self.vouchers.selected()?;
        let count = voucher.authorized_guest_count.unwrap_or(0);
        let cost = match Standing::of(voucher) {
            Standing::Expired => "It has run out and lets nobody in.".to_owned(),
            Standing::Unused => "Nobody has used it. The code stops working.".to_owned(),
            Standing::InUse | Standing::Full => format!(
                "{} came in on it. The code stops working for anyone else.",
                guests(count)
            ),
        };
        let name = voucher.name.as_deref().filter(|name| !name.is_empty());
        let question = name.map_or_else(
            || format!("Delete voucher {}?", voucher.code),
            |name| format!("Delete voucher {} ({name})?", voucher.code),
        );
        Some(Action::ShowConfirm(
            ConfirmRequest::new(
                question,
                Action::ServiceWrite(ServiceWrite::DeleteVoucher(voucher.id.clone())),
            )
            .detail(cost),
        ))
    }

    pub(super) fn voucher_hints(&self) -> Vec<(u8, Hint)> {
        let mut hints = Vec::new();
        if self.vouchers_reachable() == Some(true) {
            hints.push((1, Hint::button("c", "new", click::char_key('c'))));
        }
        if self.vouchers.selected().is_some() {
            hints.push((3, Hint::button("D", "delete", click::char_key('D'))));
        }
        hints
    }

    pub(super) fn vouchers_empty_reason(&self) -> &'static str {
        match self.vouchers_reachable() {
            None => "Waiting for the controller\u{2026}",
            Some(false) => {
                "Vouchers come from the Integration API, which this profile cannot reach. Add \
                 an API key to it to see them."
            }
            Some(true) if self.failed_reads.vouchers => {
                "Vouchers could not be read. Press ^r to try again."
            }
            Some(true) => "No hotspot vouchers on this site. Press c to make some.",
        }
    }

    /// Send the draft of new vouchers. One that cannot be sent stays open
    /// with the reason on the field to fix.
    pub(super) fn submit_vouchers(&mut self) -> Option<Action> {
        let Some(OpenForm::Vouchers(form)) = self.form.as_mut() else {
            return None;
        };
        let request = form.submit()?;
        Some(Action::ServiceWrite(ServiceWrite::CreateVouchers(
            Box::new(request),
        )))
    }
}

#[cfg(test)]
mod tests;
