//! The open detail pane: which device and tab it shows, the cursor in the
//! tab's list, and the port profiles fetched for the Ports tab.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ratatui::layout::{Position, Rect};
use ratatui::widgets::TableState;

use unifly_api::model::{PoeMode, Port, PortProfile};
use unifly_api::{Client, Device, EntityId, MacAddress};

use super::DevicesScreen;
use super::commands::{device_name, is_gateway};
use crate::tui::action::{Action, DeviceDetailTab};
use crate::tui::table::{Rows, TableScroll};
use crate::tui::widgets::click::HitMap;

/// The per-port configuration the controller holds for a switch.
#[derive(Debug, Default)]
pub(super) enum Profiles {
    /// Nothing asked for yet.
    #[default]
    Unasked,
    Loading,
    Loaded(Arc<Vec<PortProfile>>),
    /// Why the profiles cannot be shown.
    Unavailable(String),
}

/// A client the Clients tab lists.
#[derive(Debug)]
pub(super) struct ListedClient {
    pub(super) client: Arc<Client>,
    /// The device it attaches to, where that is not the open one.
    pub(super) via: Option<String>,
}

#[derive(Debug)]
pub(super) struct Detail {
    pub(super) device_id: EntityId,
    pub(super) tab: DeviceDetailTab,
    /// The cursor in the Ports or Clients list.
    pub(super) cursor: TableState,
    pub(super) scroll: TableScroll,
    pub(super) profiles: Profiles,
    /// A request for fresh profiles is out; the ones shown stay until it
    /// answers.
    pub(super) refreshing: bool,
    /// The clients of the device, once something has asked for them. New
    /// clients, or devices that are linked another way, start it over.
    clients: OnceCell<Rows<ListedClient>>,
}

impl Detail {
    pub(super) fn new(device_id: EntityId, tab: DeviceDetailTab) -> Self {
        Self {
            device_id,
            tab,
            cursor: TableState::default().with_selected(Some(0)),
            scroll: TableScroll::default(),
            profiles: Profiles::default(),
            refreshing: false,
            clients: OnceCell::new(),
        }
    }

    pub(super) fn cursor_index(&self) -> usize {
        self.cursor.selected().unwrap_or(0)
    }

    /// The fetched profile of port `index`.
    pub(super) fn profile(&self, index: u32) -> Option<&PortProfile> {
        match &self.profiles {
            Profiles::Loaded(profiles) => profiles.iter().find(|profile| profile.index == index),
            _ => None,
        }
    }
}

/// Where the detail pane and the rows of its list were last drawn.
#[derive(Debug, Default)]
pub(super) struct DetailHits {
    pub(super) pane: Rect,
    pub(super) rows: HitMap<usize>,
}

impl DetailHits {
    pub(super) fn clear(&mut self) {
        self.pane = Rect::default();
        self.rows.clear();
    }

    pub(super) fn contains(&self, column: u16, row: u16) -> bool {
        self.pane.contains(Position::new(column, row))
    }
}

/// The tabs that apply to `device`: radios only where there are any, and
/// ports only where there are any.
pub(super) fn tabs_for(device: &Device) -> Vec<DeviceDetailTab> {
    let mut tabs = vec![DeviceDetailTab::Overview];
    if device.has_access_point || !device.radios.is_empty() {
        tabs.push(DeviceDetailTab::Radios);
    }
    tabs.push(DeviceDetailTab::Clients);
    if !device.ports.is_empty() {
        tabs.push(DeviceDetailTab::Ports);
    }
    tabs
}

pub(super) fn tab_label(tab: DeviceDetailTab) -> &'static str {
    match tab {
        DeviceDetailTab::Overview => "Overview",
        DeviceDetailTab::Radios => "Radios",
        DeviceDetailTab::Clients => "Clients",
        DeviceDetailTab::Ports => "Ports",
    }
}

/// A device's ports in index order.
pub(super) fn ordered_ports(device: &Device) -> Vec<&Port> {
    let mut ports: Vec<&Port> = device.ports.iter().collect();
    ports.sort_by_key(|port| port.index);
    ports
}

/// The devices of a site by what names them as an uplink. Where two share
/// a name the first one listed has it.
struct Fleet<'a> {
    devices: &'a [Arc<Device>],
    by_mac: HashMap<&'a MacAddress, &'a Device>,
    by_id: HashMap<&'a EntityId, &'a Device>,
}

impl<'a> Fleet<'a> {
    fn new(devices: &'a [Arc<Device>]) -> Self {
        let (mut by_mac, mut by_id) = (HashMap::new(), HashMap::new());
        for device in devices {
            by_mac.entry(&device.mac).or_insert(&**device);
            by_id.entry(&device.id).or_insert(&**device);
        }
        Self {
            devices,
            by_mac,
            by_id,
        }
    }

    /// The device `client` attaches to: by uplink MAC, else uplink ID,
    /// else, for a wireless client reporting neither, by BSSID. The switch
    /// port goes with the MAC, so an ID never stands in for a MAC that
    /// names no device here.
    fn attach(&self, client: &Client) -> Option<&'a Device> {
        let found = if let Some(mac) = &client.uplink_device_mac {
            self.by_mac.get(mac)
        } else if let Some(id) = &client.uplink_device_id {
            self.by_id.get(id)
        } else {
            self.by_mac.get(client.wireless.as_ref()?.bssid.as_ref()?)
        };
        found.copied()
    }

    /// The device one hop closer to the gateway: by MAC, else by ID.
    fn above(&self, device: &Device) -> Option<&'a Device> {
        let by_mac = device.uplink_device_mac.as_ref();
        by_mac
            .and_then(|mac| self.by_mac.get(mac))
            .or_else(|| self.by_id.get(device.uplink_device_id.as_ref()?))
            .copied()
    }

    /// The devices that reach `ancestor` by following uplinks.
    fn downstream_of(&self, ancestor: &Device) -> HashSet<&'a EntityId> {
        let reaches = |device: &'a Device| {
            let mut current = device;
            // A chain longer than the fleet is a loop in the reported
            // uplinks.
            for _ in 0..self.devices.len() {
                match self.above(current) {
                    Some(above) if above.id == ancestor.id => return true,
                    Some(above) => current = above,
                    None => return false,
                }
            }
            false
        };
        let devices = self.devices.iter().map(|device| &**device);
        devices
            .filter(|device| reaches(device))
            .map(|device| &device.id)
            .collect()
    }
}

/// Whether two device lists name the same devices, linked the same way, so
/// that every client is behind the same ones.
pub(super) fn same_links(old: &[Arc<Device>], new: &[Arc<Device>]) -> bool {
    let same = |(old, new): (&Arc<Device>, &Arc<Device>)| {
        old.id == new.id
            && old.mac == new.mac
            && old.name == new.name
            && old.device_type == new.device_type
            && old.uplink_device_mac == new.uplink_device_mac
            && old.uplink_device_id == new.uplink_device_id
    };
    old.len() == new.len() && old.iter().zip(new).all(same)
}

impl DevicesScreen {
    pub(super) fn detail_device(&self) -> Option<&Arc<Device>> {
        let id = &self.detail.as_ref()?.device_id;
        self.devices.iter().find(|device| device.id == *id)
    }

    /// The clients the Clients tab lists for the open device: the ones
    /// attached to it. A gateway counts every client that reaches it, so
    /// its list also takes the clients of the devices downstream of it.
    pub(super) fn detail_clients(&self) -> &[ListedClient] {
        self.detail_rows().map_or(&[], |rows| rows)
    }

    /// The same as the table draws them.
    pub(super) fn detail_rows(&self) -> Option<&Rows<ListedClient>> {
        let device = self.detail_device()?;
        let clients = &self.detail.as_ref()?.clients;
        Some(clients.get_or_init(|| self.clients_of(device).into()))
    }

    /// Work the open device's clients out again when next asked for them.
    pub(super) fn forget_detail_clients(&mut self) {
        if let Some(detail) = &mut self.detail {
            detail.clients.take();
        }
    }

    fn clients_of(&self, open: &Device) -> Vec<ListedClient> {
        let fleet = Fleet::new(&self.devices);
        let branch = if is_gateway(open) {
            fleet.downstream_of(open)
        } else {
            HashSet::new()
        };
        self.clients
            .iter()
            .filter_map(|client| {
                let attached = fleet.attach(client)?;
                let own = attached.id == open.id;
                (own || branch.contains(&attached.id)).then(|| ListedClient {
                    client: Arc::clone(client),
                    via: (!own).then(|| device_name(attached).to_owned()),
                })
            })
            .collect()
    }

    /// Rows in the list of the open tab; zero for a tab without one.
    pub(super) fn detail_list_len(&self) -> usize {
        let (Some(detail), Some(device)) = (&self.detail, self.detail_device()) else {
            return 0;
        };
        match detail.tab {
            DeviceDetailTab::Ports => device.ports.len(),
            DeviceDetailTab::Clients => self.detail_clients().len(),
            _ => 0,
        }
    }

    /// Whether movement keys drive the open tab's own list.
    pub(super) fn detail_has_list(&self) -> bool {
        self.detail.as_ref().is_some_and(|detail| {
            matches!(
                detail.tab,
                DeviceDetailTab::Ports | DeviceDetailTab::Clients
            )
        })
    }

    pub(super) fn set_detail_cursor(&mut self, index: usize) {
        let last = self.detail_list_len().saturating_sub(1);
        if let Some(detail) = &mut self.detail {
            detail.cursor.select(Some(index.min(last)));
        }
    }

    pub(super) fn move_detail_cursor(&mut self, delta: isize) {
        let current = self.detail.as_ref().map_or(0, Detail::cursor_index);
        self.set_detail_cursor(current.saturating_add_signed(delta));
    }

    /// The port under the Ports tab's cursor.
    pub(super) fn cursor_port(&self) -> Option<(&Arc<Device>, &Port)> {
        let detail = self.detail.as_ref()?;
        if detail.tab != DeviceDetailTab::Ports {
            return None;
        }
        let device = self.detail_device()?;
        let port = ordered_ports(device).get(detail.cursor_index()).copied()?;
        Some((device, port))
    }

    /// The client under the Clients tab's cursor.
    pub(super) fn cursor_client(&self) -> Option<&Arc<Client>> {
        let detail = self.detail.as_ref()?;
        if detail.tab != DeviceDetailTab::Clients {
            return None;
        }
        let listed = self.detail_clients().get(detail.cursor_index())?;
        Some(&listed.client)
    }

    /// Put the Clients tab's cursor back on the client it was on, after
    /// the list changed around it. A client that left leaves the cursor
    /// on its row.
    pub(super) fn follow_cursor_client(&mut self, id: Option<&EntityId>) {
        let row = id.and_then(|id| {
            let mut listed = self.detail_clients().iter();
            listed.position(|listed| listed.client.id == *id)
        });
        if let (Some(row), Some(detail)) = (row, &mut self.detail) {
            detail.cursor.select(Some(row));
        }
    }

    /// Open the detail of the selected device on its Overview.
    pub(super) fn open_selected_detail(&mut self) {
        if let Some(id) = self.selected_device().map(|device| device.id.clone()) {
            self.detail = Some(Detail::new(id, DeviceDetailTab::Overview));
        }
    }

    pub(super) fn close_detail(&mut self) {
        self.detail = None;
    }

    /// Point the open detail at the selected device, staying on the same
    /// tab where that device has it, so stepping from switch to switch
    /// stays on their ports.
    pub(super) fn retarget_detail(&mut self) -> Option<Action> {
        let device = self.selected_device()?;
        let id = device.id.clone();
        let tabs = tabs_for(device);
        let detail = self.detail.as_ref()?;
        if detail.device_id == id {
            return None;
        }
        let tab = if tabs.contains(&detail.tab) {
            detail.tab
        } else {
            DeviceDetailTab::Overview
        };
        self.detail = Some(Detail::new(id, tab));
        self.load_tab()
    }

    /// Switch the open detail to `tab`.
    pub(super) fn set_detail_tab(&mut self, tab: DeviceDetailTab) -> Option<Action> {
        let detail = self.detail.as_mut()?;
        if detail.tab != tab {
            detail.tab = tab;
            detail.cursor.select(Some(0));
        }
        self.load_tab()
    }

    /// Step the open detail `step` tabs along the ones its device has.
    pub(super) fn step_detail_tab(&mut self, step: isize) -> Option<Action> {
        let tabs = tabs_for(self.detail_device()?);
        let current = self.detail.as_ref()?.tab;
        let at = tabs.iter().position(|tab| *tab == current).unwrap_or(0);
        self.set_detail_tab(tabs[super::view::wrapped(at, step, tabs.len())])
    }

    /// Ask for what the open tab needs from the controller: the port
    /// profiles when the Ports tab shows without them. Coming back to the
    /// tab after a failed read tries again.
    fn load_tab(&mut self) -> Option<Action> {
        let detail = self.detail.as_mut()?;
        if detail.tab != DeviceDetailTab::Ports
            || detail.refreshing
            || !matches!(
                detail.profiles,
                Profiles::Unasked | Profiles::Unavailable(_)
            )
        {
            return None;
        }
        if matches!(detail.profiles, Profiles::Unasked) {
            detail.profiles = Profiles::Loading;
        }
        detail.refreshing = true;
        Some(Action::RequestPortProfiles(detail.device_id.clone()))
    }

    /// Ask for the open Ports tab's profiles again, one request at a
    /// time, keeping what is shown until the answer lands.
    pub(super) fn refresh_profiles(&mut self) -> Option<Action> {
        let detail = self.detail.as_mut()?;
        if detail.tab != DeviceDetailTab::Ports
            || detail.refreshing
            || matches!(detail.profiles, Profiles::Unasked | Profiles::Loading)
        {
            return None;
        }
        detail.refreshing = true;
        Some(Action::RequestPortProfiles(detail.device_id.clone()))
    }

    /// Keep the open detail valid after its device changed: a tab the
    /// device no longer has falls back to Overview, and the cursor stays
    /// inside the list.
    pub(super) fn reconcile_detail(&mut self) {
        let Some(tabs) = self.detail_device().map(|device| tabs_for(device)) else {
            return;
        };
        if let Some(detail) = &mut self.detail
            && !tabs.contains(&detail.tab)
        {
            detail.tab = DeviceDetailTab::Overview;
        }
        let cursor = self.detail.as_ref().map_or(0, Detail::cursor_index);
        self.set_detail_cursor(cursor);
    }

    pub(super) fn apply_port_profiles(&mut self, device: &EntityId, profiles: Profiles) {
        if let Profiles::Loaded(ports) = &profiles {
            for port in ports.iter() {
                if let Some(mode @ (PoeMode::Auto | PoeMode::Passive24V | PoeMode::Passthrough)) =
                    port.poe_mode
                {
                    self.poe_on_modes.insert((device.clone(), port.index), mode);
                }
            }
        }
        if let Some(detail) = &mut self.detail
            && detail.device_id == *device
        {
            detail.profiles = profiles;
            detail.refreshing = false;
        }
    }
}
