//! The keys that do something right now. The status bar and the help both
//! list them from here, so neither can name a key that the row under the
//! cursor does not take.

use crossterm::event::KeyCode;

use super::NetworksScreen;
use crate::tui::action::NetworksSubTab;
use crate::tui::widgets::click::Hint;

pub(super) struct Offer {
    /// How soon the status bar drops it when room is short: the highest
    /// goes first.
    rank: u8,
    key: &'static str,
    press: KeyCode,
    /// What the status bar calls it, or `None` to leave it to the help.
    label: Option<&'static str>,
    help: &'static str,
}

impl Offer {
    /// A letter that acts on the selected row or on its list.
    pub(super) fn letter(
        rank: u8,
        key: &'static str,
        label: &'static str,
        help: &'static str,
    ) -> Self {
        Self {
            rank,
            key,
            press: key.chars().next().map_or(KeyCode::Null, KeyCode::Char),
            label: Some(label),
            help,
        }
    }

    pub(super) fn hint(&self) -> Option<(u8, Hint)> {
        let label = self.label?;
        Some((self.rank, Hint::button(self.key, label, self.press)))
    }

    pub(super) fn help(&self) -> (&'static str, &'static str) {
        (self.key, self.help)
    }
}

impl NetworksScreen {
    /// What works on the selected entry, behind the way into its detail
    /// and ahead of the way out of it. A form has the keyboard while it is
    /// open and shows its own keys.
    pub(super) fn offers(&self) -> Vec<Offer> {
        if self.form.is_some() {
            return Vec::new();
        }
        let list = self.active();
        let open = list.detail_open();
        let mut offers = Vec::new();
        if list.len() > 0 {
            offers.push(Offer {
                rank: 0,
                key: "Enter",
                press: KeyCode::Enter,
                label: (!open).then_some("detail"),
                help: "Show / hide the detail",
            });
        }
        offers.extend(match self.sub_tab {
            NetworksSubTab::Networks => self.network_offers(),
            NetworksSubTab::Dns => self.dns_offers(),
            NetworksSubTab::Vpn => self.vpn_offers(),
            NetworksSubTab::Vouchers => self.voucher_offers(),
        });
        if open {
            offers.push(Offer {
                rank: 0,
                key: "Esc",
                press: KeyCode::Esc,
                label: Some("close"),
                help: "Hide the detail",
            });
        }
        offers
    }
}
