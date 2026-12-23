//! Networks screen: the site's networks and the services they offer, one
//! sub-tab each. Every sub-tab is a table with a detail panel, and forms
//! open over it for what can be edited or created.

mod dns;
mod edit;
mod form;
mod input;
mod list;
mod render;
mod state;
mod subnet;
mod usage;
mod vouchers;
mod vpn;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use color_eyre::eyre::Result;
use crossterm::event::{KeyEvent, MouseEvent};
use ratatui::Frame;
use ratatui::layout::Rect;
use tokio::sync::mpsc::UnboundedSender;

use unifly_api::model::{DnsPolicy, FirewallZone, Voucher};
use unifly_api::store::FailedReads;
use unifly_api::{Client, Device, EntityId, Network};

use crate::tui::action::{Access, Action, NetworksSubTab};
use crate::tui::component::{Component, LIST_HELP};
use crate::tui::copy::Copyable;
use crate::tui::widgets::click::{Click, Hint, HitMap};

use self::form::OpenForm;
use self::list::List;
use self::usage::Usage;
use self::vpn::VpnTab;

pub(crate) use self::dns::{answer as dns_record_answer, owner_name as dns_record_name};
pub(crate) use self::vpn::listing as vpn_listing;

pub struct NetworksScreen {
    focused: bool,
    sub_tab: NetworksSubTab,
    /// What the controller can reach, once it has connected.
    access: Option<Access>,
    networks: List<Network>,
    dns: List<DnsPolicy>,
    vpn: VpnTab,
    vouchers: List<Voucher>,
    /// Which of the DNS records and vouchers could not be read last time.
    failed_reads: FailedReads,
    /// Firewall zones, for a network's zone name.
    zones: Arc<Vec<Arc<FirewallZone>>>,
    /// Clients and devices, for what is at an address.
    clients: Arc<Vec<Arc<Client>>>,
    devices: Arc<Vec<Arc<Device>>>,
    /// How much each network is used. Unknown until the clients arrive.
    usage: Option<HashMap<EntityId, Usage>>,
    form: Option<OpenForm>,
    /// What the last frame drew where, for clicks.
    hits: RefCell<HitMap<Click>>,
    action_tx: Option<UnboundedSender<Action>>,
}

impl Default for NetworksScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl Component for NetworksScreen {
    fn init(&mut self, action_tx: UnboundedSender<Action>) -> Result<()> {
        self.action_tx = Some(action_tx);
        Ok(())
    }

    fn handle_key_event(&mut self, key: KeyEvent) -> Result<Option<Action>> {
        Ok(self.handle_key_input(key))
    }

    fn handle_mouse_event(&mut self, mouse: MouseEvent) -> Result<Option<Action>> {
        Ok(self.handle_mouse_input(mouse))
    }

    fn handle_paste(&mut self, text: &str) -> Option<Action> {
        let form = self.form.as_mut()?.get_mut();
        if !form.is_saving() {
            form.paste_text(text);
        }
        None
    }

    fn update(&mut self, action: &Action) -> Result<Option<Action>> {
        if let Action::NetworkDeleteChecked { id, name, confirm } = action {
            return Ok(Some(self.answer_delete_check(id, name, confirm)));
        }
        self.apply_action(action);
        Ok(match action {
            Action::Tick => self.vpn_request(),
            _ => None,
        })
    }

    fn render(&self, frame: &mut Frame, area: Rect) {
        self.render_screen(frame, area);
    }

    fn captures_input(&self) -> bool {
        self.form.is_some()
    }

    fn search_query(&self) -> Option<&str> {
        Some(self.active().query())
    }

    fn hints(&self) -> Vec<(u8, Hint)> {
        self.status_hints()
    }

    fn copyable(&self) -> Vec<Copyable> {
        match self.sub_tab {
            NetworksSubTab::Networks => self.networks.selected().map(|network| {
                let known_by = network.subnet.as_ref().map_or_else(
                    || Copyable::new("name", network.name.as_str()),
                    |subnet| Copyable::new("subnet", subnet.as_str()),
                );
                vec![known_by, Copyable::id(&network.id)]
            }),
            NetworksSubTab::Dns => self.dns.selected().map(|record| dns::copyable(record)),
            NetworksSubTab::Vpn => self.vpn.list.selected().map(|row| vpn::copyable(row)),
            NetworksSubTab::Vouchers => self
                .vouchers
                .selected()
                .map(|voucher| vouchers::copyable(voucher)),
        }
        .unwrap_or_default()
    }

    fn help(&self) -> Vec<(&'static str, &'static str)> {
        if let Some(form) = &self.form {
            return form.help();
        }
        let mut keys = LIST_HELP.to_vec();
        keys.extend([
            ("h/l \u{2190}/\u{2192}", "Previous / next sub-tab"),
            ("Enter", "Show / hide the detail"),
            ("Esc", "Hide the detail"),
        ]);
        let own: &[_] = match self.sub_tab {
            NetworksSubTab::Networks => &[
                ("e", "Edit the network"),
                ("c", "Create a network"),
                ("D", "Delete the network"),
            ],
            NetworksSubTab::Dns => &[
                ("E", "Enable / disable"),
                ("c", "Add a DNS record"),
                ("D", "Delete the record"),
            ],
            NetworksSubTab::Vpn => &[("R", "Restart a connection")],
            NetworksSubTab::Vouchers => &[("c", "Create vouchers"), ("D", "Delete the voucher")],
        };
        keys.extend(own);
        keys
    }

    fn focused(&self) -> bool {
        self.focused
    }

    fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    fn id(&self) -> &'static str {
        "Networks"
    }
}
