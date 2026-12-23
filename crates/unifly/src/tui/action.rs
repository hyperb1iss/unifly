//! All possible UI actions. Actions are the sole mechanism for state mutation.

use std::net::IpAddr;
use std::sync::Arc;

use crossterm::event::KeyEvent;
use serde_json::Value;
use unifly_api::model::{
    AclRule, Alarm, DnsPolicy, FirewallPolicy, FirewallZone, NatPolicy, PoeMode, PortProfile,
    Voucher, WifiBroadcast,
};
use unifly_api::session_models::{ChannelAvailability, RogueAp};
use unifly_api::store::FailedReads;
use unifly_api::{
    Client, CreateDnsPolicyRequest, CreateNetworkRequest, CreateVouchersRequest, Device, EntityId,
    Event, EventHistoryQuery, Network, UpdateNetworkRequest, VpnInventory,
};

use crate::tui::app::Target;
use crate::tui::copy::Copyable;
use crate::tui::screen::ScreenId;

/// Client type filter for the clients screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientTypeFilter {
    All,
    Wireless,
    Wired,
    Vpn,
    Guest,
    /// Blocked clients, including the ones that are off the network.
    Blocked,
}

impl ClientTypeFilter {
    /// All filters in filter-bar order.
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Wireless,
        Self::Wired,
        Self::Vpn,
        Self::Guest,
        Self::Blocked,
    ];
}

/// Device detail sub-tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeviceDetailTab {
    #[default]
    Overview,
    Radios,
    Clients,
    Ports,
}

impl DeviceDetailTab {
    /// All tabs in tab-bar order.
    pub const ALL: [Self; 4] = [Self::Overview, Self::Radios, Self::Clients, Self::Ports];
}

/// One change to a switch port's configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortChange {
    /// Give the port this label.
    Rename(String),
    /// Set how the port supplies PoE.
    Poe(PoeMode),
}

/// Firewall view sub-tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FirewallSubTab {
    #[default]
    Policies,
    Zones,
    AclRules,
    NatPolicies,
}

impl FirewallSubTab {
    /// All tabs in tab-bar order.
    pub const ALL: [Self; 4] = [
        Self::Policies,
        Self::Zones,
        Self::AclRules,
        Self::NatPolicies,
    ];
}

/// Networks screen sub-tab: the networks, then the services they offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NetworksSubTab {
    #[default]
    Networks,
    Dns,
    Vpn,
    Vouchers,
}

impl NetworksSubTab {
    pub const ALL: [Self; 4] = [Self::Networks, Self::Dns, Self::Vpn, Self::Vouchers];
}

/// A write to one of the network's services. Each is checked against
/// what the controller reports afterwards.
#[derive(Debug, Clone)]
pub enum ServiceWrite {
    SetDnsEnabled {
        id: EntityId,
        on: bool,
    },
    DeleteDns(EntityId),
    CreateDns(Box<CreateDnsPolicyRequest>),
    CreateVouchers(Box<CreateVouchersRequest>),
    DeleteVoucher(EntityId),
    /// Dial a VPN client connection again. The name is as the screen shows
    /// it: the store holds no VPNs to look it up in.
    RestartVpn {
        id: EntityId,
        name: String,
    },
}

/// WiFi dashboard sub-tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WifiSubTab {
    #[default]
    Overview,
    Clients,
    Ssids,
    Neighbors,
    Roaming,
}

impl WifiSubTab {
    pub const ALL: [Self; 5] = [
        Self::Overview,
        Self::Clients,
        Self::Ssids,
        Self::Neighbors,
        Self::Roaming,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Clients => "Clients",
            Self::Ssids => "SSIDs",
            Self::Neighbors => "Neighbors",
            Self::Roaming => "Roaming",
        }
    }

    pub fn next(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|tab| *tab == self)
            .unwrap_or_default();
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|tab| *tab == self)
            .unwrap_or_default();
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Sort field for the WiFi dashboard tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WifiSortField {
    #[default]
    Health,
    Name,
    Clients,
    Channel,
    Signal,
    Roams,
    Security,
    Time,
}

/// WiFi band selector used by the dashboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WifiBand {
    #[default]
    TwoGhz,
    FiveGhz,
    SixGhz,
}

impl WifiBand {
    pub const ALL: [Self; 3] = [Self::TwoGhz, Self::FiveGhz, Self::SixGhz];

    pub fn label(self) -> &'static str {
        match self {
            Self::TwoGhz => "2.4 GHz",
            Self::FiveGhz => "5 GHz",
            Self::SixGhz => "6 GHz",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::TwoGhz => "2.4G",
            Self::FiveGhz => "5G",
            Self::SixGhz => "6G",
        }
    }

    pub fn next(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|band| *band == self)
            .unwrap_or_default();
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|band| *band == self)
            .unwrap_or_default();
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Stats time period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatsPeriod {
    #[default]
    OneHour,
    TwentyFourHours,
    SevenDays,
    ThirtyDays,
}

impl StatsPeriod {
    /// All periods in period-bar order.
    pub const ALL: [Self; 4] = [
        Self::OneHour,
        Self::TwentyFourHours,
        Self::SevenDays,
        Self::ThirtyDays,
    ];

    /// Session API interval string for `stat/report` endpoints.
    pub fn api_interval(self) -> &'static str {
        match self {
            Self::OneHour | Self::TwentyFourHours => "5minutes",
            Self::SevenDays => "hourly",
            Self::ThirtyDays => "daily",
        }
    }

    /// Duration of this period in seconds, used to compute the `start` epoch
    /// for `stat/report` requests.
    pub fn duration_secs(self) -> i64 {
        match self {
            Self::OneHour => 3_600,
            Self::TwentyFourHours => 86_400,
            Self::SevenDays => 7 * 86_400,
            Self::ThirtyDays => 30 * 86_400,
        }
    }

    /// Duration of each report bucket in seconds.
    pub fn bucket_duration_secs(self) -> i64 {
        match self {
            Self::OneHour | Self::TwentyFourHours => 5 * 60,
            Self::SevenDays => 60 * 60,
            Self::ThirtyDays => 24 * 60 * 60,
        }
    }
}

/// Historical stats data fetched from the controller.
#[derive(Debug, Clone, Default)]
pub struct StatsData {
    /// The period the series cover.
    pub period: StatsPeriod,
    /// WAN TX bandwidth: `(epoch_secs, bytes_per_sec)`
    pub bandwidth_tx: Vec<(f64, f64)>,
    /// WAN RX bandwidth: `(epoch_secs, bytes_per_sec)`
    pub bandwidth_rx: Vec<(f64, f64)>,
    /// Client count over time: `(epoch_secs, count)`
    pub client_counts: Vec<(f64, f64)>,
    /// Top DPI applications: `(name, total_bytes)`
    pub dpi_apps: Vec<(String, u64)>,
    /// Top DPI categories: `(name, total_bytes)`
    pub dpi_categories: Vec<(String, u64)>,
    /// Why application or category traffic could not be read.
    pub dpi_error: Option<String>,
    /// Whether the DPI totals were read for this snapshot, rather than
    /// reused from an earlier one.
    pub dpi_fetched: bool,
}

/// Notification severity level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationLevel {
    Info,
    Success,
    Warning,
    Error,
}

/// A toast notification.
#[derive(Debug, Clone)]
pub struct Notification {
    /// The app's own words. A name in them is as the screens show it.
    pub message: String,
    /// What the controller or the system said, as it came. It can name
    /// anything, so a redacting session hides more in it.
    pub cause: Option<String>,
    pub level: NotificationLevel,
}

impl Notification {
    fn new(message: impl Into<String>, level: NotificationLevel) -> Self {
        Self {
            message: message.into(),
            cause: None,
            level,
        }
    }

    pub fn success(msg: impl Into<String>) -> Self {
        Self::new(msg, NotificationLevel::Success)
    }

    pub fn error(msg: impl Into<String>) -> Self {
        Self::new(msg, NotificationLevel::Error)
    }

    pub fn info(msg: impl Into<String>) -> Self {
        Self::new(msg, NotificationLevel::Info)
    }

    pub fn warning(msg: impl Into<String>) -> Self {
        Self::new(msg, NotificationLevel::Warning)
    }

    /// An error with nothing to add to what the controller said.
    pub fn failure(error: impl std::fmt::Display) -> Self {
        Self::error("").because(error)
    }

    /// Add what the controller or the system said, after a colon.
    #[must_use]
    pub fn because(self, cause: impl std::fmt::Display) -> Self {
        Self {
            cause: Some(cause.to_string()),
            ..self
        }
    }

    /// Whether it says that something did not go as asked.
    pub fn failed(&self) -> bool {
        matches!(
            self.level,
            NotificationLevel::Warning | NotificationLevel::Error
        )
    }

    /// For a write whose bad news arrives after the session moved to
    /// another controller. It gives no names: a redacting session masks
    /// those of the controller it is on now.
    pub fn left_behind() -> Self {
        Self::warning(
            "A change sent before the connection switched may not have gone through. \
             Check it on that controller.",
        )
    }
}

/// One write to an SSID.
#[derive(Debug, Clone)]
pub enum SsidChange {
    Update(Box<unifly_api::UpdateWifiBroadcastRequest>),
    Delete,
}

/// What the connected controller can reach. Screens use it to say why
/// something is empty instead of drawing a bare table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Access {
    /// The Integration API (networks, WiFi, firewall, ACL, DNS).
    pub integration: bool,
    /// Session HTTP (stats, events, WiFi observability, NAT, ports).
    pub session: bool,
    /// The live event WebSocket.
    pub live_events: bool,
}

/// The toasts for one command: what shows while it runs, and what
/// replaces that once the controller has accepted it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub pending: String,
    pub done: String,
}

impl Notice {
    pub fn new(pending: impl Into<String>, done: impl Into<String>) -> Self {
        Self {
            pending: pending.into(),
            done: done.into(),
        }
    }
}

/// A one-line question. The answer goes back to the screen that asked as
/// [`Action::PromptSubmitted`]; the screen remembers what it asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromptRequest {
    /// The dialog title, such as `Fixed IP for nas-vault`.
    pub title: String,
    /// What to type, shown above the field.
    pub label: String,
    /// The value the field starts with.
    pub initial: String,
    /// A line of guidance under the field.
    pub hint: Option<String>,
    /// Whether the typed value is drawn masked.
    pub secret: bool,
}

/// A zone pair's user policies in evaluation order: those before its
/// system-defined policies, and those after.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PairOrder {
    pub before: Vec<EntityId>,
    pub after: Vec<EntityId>,
}

/// A drafted policy move as the Firewall screen showed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyMove {
    /// The zone pair's order when the move was applied.
    pub started: PairOrder,
    /// The order the draft leaves it in.
    pub drafted: PairOrder,
    /// Whether the table showed the pair's system-defined policies.
    /// Without them it cannot tell the halves apart, and both orders hold
    /// every policy in `before`.
    pub split_shown: bool,
}

/// A yes/no setting of a firewall rule that the Firewall screen flips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleSwitch {
    PolicyEnabled,
    PolicyLogging,
    AclEnabled,
    NatEnabled,
}

/// A question the user answers before `action` is dispatched.
#[derive(Debug, Clone)]
pub struct ConfirmRequest {
    /// The question, such as `Restart sw-core?`.
    pub prompt: String,
    /// What saying yes costs, on its own line.
    pub detail: Option<String>,
    /// Dispatched on yes.
    pub action: Box<Action>,
}

impl ConfirmRequest {
    pub fn new(prompt: impl Into<String>, action: Action) -> Self {
        Self {
            prompt: prompt.into(),
            detail: None,
            action: Box::new(action),
        }
    }

    #[must_use]
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

/// Every state transition in the TUI is expressed as an Action.
#[derive(Debug, Clone)]
pub enum Action {
    // ── Lifecycle ──────────────────────────────────────────────────
    Quit,
    Tick,
    Invalidate,
    ChartPeak,
    Resize(u16, u16),

    // ── Navigation ────────────────────────────────────────────────
    SwitchScreen(ScreenId),
    /// Clear the terminal and draw the whole frame again.
    Repaint,
    /// Fetch the controller's data now, or retry a failed connection.
    Refresh,
    /// Switch to the Devices screen with this device's detail open.
    ShowDevice(EntityId),
    /// Switch to the Clients screen with this client's detail open.
    ShowClient(EntityId),
    /// Switch to the Events screen's Alarms view, on this alarm if given.
    ShowAlarms(Option<EntityId>),
    /// Inspect a site-scoped MAC without changing the current screen.
    DiagnoseClient(unifly_api::MacAddress),
    /// A screen's answer to a tap on a key hint: the App handles the key
    /// at once, as if it had been typed.
    PressKey(KeyEvent),
    GoBack,

    // ── Jumps ─────────────────────────────────────────────────────
    /// Open the palette over the active screen, or close it.
    TogglePalette,
    /// Pick a theme, previewed on the screen behind the picker.
    OpenThemePicker,
    /// Select this network on the Networks screen, with its detail open.
    ShowNetwork(EntityId),
    /// Open a DNS record, VPN, or voucher on its sub-tab of the Networks
    /// screen.
    ShowService(NetworksSubTab, EntityId),
    /// Select this SSID on the WiFi screen, with its detail open.
    ShowSsid(EntityId),
    /// Select this row of a Firewall sub-tab, with its detail open.
    ShowFirewallRule(FirewallSubTab, EntityId),

    /// Copy this. It carries the value and not where it was selected,
    /// because an update can move the selection before it is handled.
    Copy(Copyable),
    /// Go to an entry of the jump palette.
    JumpTo(Target),

    /// Something background work got from a controller, or did to it, and
    /// which controller that was: they are counted as the session moves
    /// from one to the next. The app acts on it only while that is the one
    /// it is connected to. Sent through
    /// [`Deliveries`](crate::tui::data_bridge::Deliveries).
    FromController {
        generation: u64,
        action: Box<Action>,
    },

    // ── Data Events (from unifly-core streams) ─────────────────────
    DevicesUpdated(Arc<Vec<Arc<Device>>>),
    ClientsUpdated(Arc<Vec<Arc<Client>>>),
    NetworksUpdated(Arc<Vec<Arc<Network>>>),
    FirewallPoliciesUpdated(Arc<Vec<Arc<FirewallPolicy>>>),
    FirewallZonesUpdated(Arc<Vec<Arc<FirewallZone>>>),
    AclRulesUpdated(Arc<Vec<Arc<AclRule>>>),
    NatPoliciesUpdated(Arc<Vec<Arc<NatPolicy>>>),
    WifiBroadcastsUpdated(Arc<Vec<Arc<WifiBroadcast>>>),
    EventReceived(Arc<Event>),
    HealthUpdated(Arc<Vec<unifly_api::HealthSummary>>),
    /// The last refresh could not read site health, so what screens hold
    /// is from an earlier one.
    HealthFailed,
    WifiNeighborsUpdated(Arc<Vec<RogueAp>>),
    WifiChannelsUpdated(Arc<Vec<ChannelAvailability>>),
    WifiClientDetailLoaded {
        id: EntityId,
        /// The address it was looked up by, as the screens show it.
        address: IpAddr,
        data: Arc<Value>,
    },
    WifiClientDetailFailed {
        id: EntityId,
        error: String,
    },
    WifiRoamHistoryLoaded {
        mac: String,
        events: Arc<Vec<Value>>,
    },
    WifiRoamHistoryFailed {
        mac: String,
        error: String,
    },

    // ── Connection Status ─────────────────────────────────────────
    Connecting,
    Connected,
    Disconnected(String),
    Reconnecting {
        attempt: u32,
    },
    RetryConnect,
    /// What the controller can reach, sent once it has connected.
    AccessUpdated(Access),
    /// A different controller is about to connect: every screen drops the
    /// data it holds, so nothing from the old one stays on screen.
    ControllerChanged,

    // ── Device Selection ──────────────────────────────────────────
    CloseDetail,

    // ── Client Selection ──────────────────────────────────────────
    WifiSubTab(WifiSubTab),
    WifiFocusAp(Option<EntityId>),
    WifiToggleChannelMap,
    WifiSortColumn(WifiSortField),
    WifiBandSelect(WifiBand),

    // ── Firewall ──────────────────────────────────────────────────
    FirewallSubTab(FirewallSubTab),

    // ── Network Editing ──────────────────────────────────────────
    NetworkSave(EntityId, Box<UpdateNetworkRequest>),
    NetworkEditResult(Result<(), String>),

    // ── Device Commands ───────────────────────────────────────────
    RequestRestart(EntityId),
    RequestLocate(EntityId),
    RequestUpgrade(EntityId),
    RequestPortPowerCycle(EntityId, u32),

    // ── Client Commands ───────────────────────────────────────────
    RequestBlockClient(EntityId),
    RequestUnblockClient(EntityId),
    RequestKickClient(EntityId),
    RequestForgetClient(EntityId),
    RequestWifiNeighbors(Option<i64>),
    RequestWifiChannels,
    RequestWifiClientDetail(EntityId),
    RequestWifiRoamHistory {
        mac: String,
        limit: Option<u32>,
    },

    // ── Confirm Dialog ────────────────────────────────────────────
    ShowConfirm(ConfirmRequest),
    /// Ask for one line of text.
    OpenPrompt(PromptRequest),
    /// The prompt's answer, delivered to the active screen.
    PromptSubmitted(String),

    // ── Search ────────────────────────────────────────────────────
    OpenSearch,
    CloseSearch,
    SearchInput(String),
    SearchSubmit,

    // ── Help / About ───────────────────────────────────────────────
    ToggleHelp,
    ToggleAbout,

    // ── Notifications ─────────────────────────────────────────────
    Notify(Notification),
    /// Dismiss every warning and error toast.
    DismissNotification,
    /// Dismiss one toast, by its id.
    DismissToast(u64),
    /// Show or hide the list of past notifications.
    ToggleNotices,
    /// Run a command on the controller, with toasts for its progress.
    Run {
        command: Box<unifly_api::Command>,
        notice: Notice,
    },
    /// The controller accepted a locate command: the LED of this device
    /// is now on or off.
    LocateSet(EntityId, bool),
    /// A command or other controller operation finished: its progress
    /// toast, when it has one, becomes this notification.
    OpFinished {
        progress: Option<u64>,
        notification: Notification,
        /// Whether it was sent to change something. Only then is its
        /// failure news once the session is on another controller.
        write: bool,
    },

    // ── Stats ─────────────────────────────────────────────────────
    RequestStats(StatsPeriod),
    StatsUpdated(StatsData),

    // ── Events Screen ─────────────────────────────────────────────
    /// Pause the live event feed, or resume it.
    ToggleEventPause,

    // ── Settings ────────────────────────────────────────────────────
    OpenSettings,
    CloseSettings,

    // ── Donate ───────────────────────────────────────────────────
    OpenDonate,
    SetShowDonate(bool),

    // ── networks-firewall ──
    /// Create the network the form describes.
    NetworkCreate(Box<CreateNetworkRequest>),
    /// Check what uses a network, then ask before deleting it.
    RequestDeleteNetwork(EntityId),
    /// The check of what uses a network is back. `confirm` is the
    /// question to ask, where the user is still on that network with
    /// nothing else open; anywhere else it would take keys meant for
    /// something else.
    NetworkDeleteChecked {
        id: EntityId,
        name: String,
        confirm: Box<ConfirmRequest>,
    },
    /// Write this policy's drafted move to the controller. It names the
    /// policy and the order the draft was made on, so a refresh queued
    /// ahead of the action cannot redirect the move, and an order that
    /// changed under the draft is caught before anything is written.
    MovePolicy {
        policy: Arc<FirewallPolicy>,
        plan: Box<PolicyMove>,
    },
    /// A policy move ended; `moved` says whether the order changed.
    PolicyMoveSettled {
        moved: bool,
    },
    /// Flip one switch of a firewall rule and check, once the data has
    /// been fetched again, that the controller did.
    SetRuleSwitch {
        id: EntityId,
        switch: RuleSwitch,
        on: bool,
    },
    // ── services ──────────────────────────────────────────────────
    NetworksSubTab(NetworksSubTab),
    DnsPoliciesUpdated(Arc<Vec<Arc<DnsPolicy>>>),
    VouchersUpdated(Arc<Vec<Arc<Voucher>>>),
    /// Which of the two could not be read last time, so what screens hold
    /// of it is old, or missing.
    ServiceReads(FailedReads),
    ServiceWrite(ServiceWrite),
    /// The open create form's request is back: the new entry to select
    /// once the list shows it, or why nothing was created.
    ServiceCreated(Result<Option<EntityId>, String>),
    /// Read the site's VPNs and their state.
    RequestVpn,
    VpnFetched(Result<Arc<VpnInventory>, String>),

    // ── WiFi ──────────────────────────────────────────────────────
    /// The neighbor scan could not be read; the WiFi screen shows why.
    WifiNeighborsFailed(String),
    /// The regulatory channel list could not be read.
    WifiChannelsFailed(String),
    /// Read one SSID in full: the controller's list leaves most of its
    /// settings out.
    RequestWifiBroadcastDetail(EntityId),
    WifiBroadcastDetailLoaded {
        id: EntityId,
        detail: Arc<WifiBroadcast>,
    },
    WifiBroadcastDetailFailed {
        id: EntityId,
        error: String,
    },
    /// Read whether an SSID hides its name, then ask before flipping it.
    RequestSsidVisibilityToggle(EntityId),
    /// The record a visibility toggle just read from the controller.
    WifiSsidVisibilityRead {
        id: EntityId,
        detail: Arc<WifiBroadcast>,
    },
    /// Open the rename prompt for an SSID, on `typed` when a first answer
    /// could not be used. The App seeds it from the controller's own name.
    RequestSsidRename {
        id: EntityId,
        typed: Option<String>,
    },
    /// Check a new SSID name against the controller's names, then ask
    /// before renaming.
    RequestSsidRenameTo {
        id: EntityId,
        name: String,
    },
    /// Change or delete one SSID, check that it took, and read it again.
    /// A second write to an SSID waits for the first to end.
    WifiSsidWrite {
        id: EntityId,
        change: SsidChange,
        notice: Notice,
    },
    /// A write to this SSID ended, whether or not it took. `detail` is
    /// the record read back after it, when that read worked.
    WifiSsidWriteSettled {
        id: EntityId,
        detail: Option<Arc<WifiBroadcast>>,
    },
    /// Open a prompt for the SSIDs tab at once, unless a dialog is up: a
    /// prompt queued behind a dialog would take the keys meant for it.
    RequestSsidPrompt(PromptRequest),
    // ── monitor ───────────────────────────────────────────────────
    /// Fetch events from further back than the feed holds. `id` names the
    /// request, so its result can be told from one that was cancelled.
    RequestEventHistory {
        id: u64,
        query: EventHistoryQuery,
    },
    /// The events a history fetch returned, for the Events screen to merge.
    EventHistoryLoaded {
        id: u64,
        query: EventHistoryQuery,
        events: Arc<Vec<Arc<Event>>>,
    },
    EventHistoryFailed {
        id: u64,
        message: String,
    },
    /// Stop the history fetch in flight.
    CancelEventHistory,
    /// Fetch the controller's alarms.
    RequestAlarms,
    AlarmsLoaded(Arc<Vec<Alarm>>),
    AlarmsFailed(String),
    /// A stats fetch for this period is under way.
    StatsLoading(StatsPeriod),
    /// A stats fetch for this period failed.
    StatsFailed {
        period: StatsPeriod,
        message: String,
    },
    /// Load a stats period again because the user asked: nothing cached
    /// stands in for a fresh read.
    ReloadStats(StatsPeriod),
    // ── devices-clients ───────────────────────────────────────────
    /// Adopt the pending device with this ID, after a confirmation.
    RequestAdoptDevice(EntityId),
    /// Push a device's configuration to it again, after a confirmation.
    RequestProvision(EntityId),
    /// Fetch a device's per-port configuration for the Devices screen.
    RequestPortProfiles(EntityId),
    PortProfilesLoaded {
        device: EntityId,
        ports: Arc<Vec<PortProfile>>,
    },
    PortProfilesFailed {
        device: EntityId,
        error: String,
    },
    /// Change one port's configuration on the controller.
    RequestPortUpdate {
        device: EntityId,
        port: u32,
        change: PortChange,
    },
    /// Reserve `ip` for a client on the network whose subnet holds it.
    RequestSetFixedIp {
        client: EntityId,
        ip: std::net::Ipv4Addr,
    },
    /// Drop a client's reserved address, after a confirmation.
    RequestRemoveFixedIp(EntityId),
    /// Fetch the blocked clients that are off the connected list.
    RequestBlockedClients,
    BlockedClientsLoaded(Arc<Vec<Arc<Client>>>),
    /// Why the blocked clients cannot be listed.
    BlockedClientsFailed(String),
    // ── setup ────────────────────────────────────────────────────
    /// A connection test started by the setup wizard or Settings finished.
    /// Only the test with this generation may act on it.
    SetupProbeFinished {
        generation: u64,
        result: Box<crate::tui::forms::probe::ProbeResult>,
    },
    /// The save that follows a passed test finished: the notices to show,
    /// or why nothing was saved.
    SetupSaveFinished {
        generation: u64,
        result: Result<Vec<String>, String>,
    },
    /// Which credentials the keyring holds for a profile a form is showing.
    SetupKeyringChecked {
        profile: String,
        api_key: bool,
        password: bool,
    },
    /// Connect the session with a profile a form has tested and saved.
    ApplyConnection {
        profile_name: String,
        config: Box<unifly_api::ControllerConfig>,
        notices: Vec<String>,
        /// The launch flags the connection was tested under, which stay
        /// in force for the session.
        flags: crate::config::resolve::ConnectionOverrides,
    },
    /// Show another saved profile in Settings.
    SettingsShowProfile(String),
    /// Open the setup wizard for a new profile with this name.
    SetupNewProfile(String),
    /// Leave a setup wizard that was opened from a running session.
    SetupCancelled,
}

impl Action {
    /// Whether this came without the user: an answer to work in the
    /// background, or a tick. It waits for the next frame, so that nothing
    /// changes under a key but what the user did since the last one.
    pub(super) fn is_arrival(&self) -> bool {
        matches!(
            self,
            Self::FromController { .. }
                | Self::SetupProbeFinished { .. }
                | Self::SetupSaveFinished { .. }
                | Self::SetupKeyringChecked { .. }
                | Self::Tick
        )
    }

    /// Whether this says that a write did not go as asked.
    pub(super) fn is_failed_write(&self) -> bool {
        match self {
            Self::ServiceCreated(result) => result.is_err(),
            Self::NetworkEditResult(result) => result.is_err(),
            Self::OpFinished {
                notification,
                write: true,
                ..
            } => notification.failed(),
            _ => false,
        }
    }
}

#[cfg(test)]
impl Action {
    /// The action itself, without the mark of the controller it is from.
    pub(super) fn inner(&self) -> &Self {
        match self {
            Self::FromController { action, .. } => action,
            other => other,
        }
    }
}
