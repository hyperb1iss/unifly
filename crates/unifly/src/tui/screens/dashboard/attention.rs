//! What on the site is worth a look, worst first, and what could not be
//! looked at.
//!
//! Every row comes from data the screen already holds. One problem gets
//! one row: devices that are down only because their uplink is fold into
//! the uplink's row, and an alarm or a subsystem state that a device's own
//! row explains is left out.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

use jiff::{SignedDuration, Timestamp};
use unifly_api::model::{Alarm, EventSeverity, UplinkMedium};
use unifly_api::{Device, DeviceState, EntityId, MacAddress};

use super::DashboardScreen;
use super::experience;
use super::helpers::{client_name, device_name};
use super::subsystems::{HealthState, Subsystem, counted};
use crate::tui::action::Action;
use crate::tui::screen::ScreenId;
use crate::tui::screens::link::Link;
use crate::tui::table::reselect;

/// Alarms listed one by one. Controllers keep every alarm nobody has
/// archived, so past this the rest share a row.
const LISTED_ALARMS: usize = 4;
/// CPU or memory use, in percent, that leaves a device no headroom.
const BUSY_PCT: f64 = 90.0;
/// How long a restart stays news.
const RESTART_NEWS_SECS: u64 = 600;
/// Clients an access point's score needs behind it. Below this a low
/// score is about one client, not the access point.
const SCORED_CLIENTS: u32 = 3;

/// How bad it is, worst first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Level {
    Critical,
    Warning,
    Notice,
}

/// The dot a row starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mark {
    /// A device's state, as the Devices screen draws it.
    Device(DeviceState),
    Level,
}

/// What a row is about, which keeps the cursor on it across refreshes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Topic {
    Link,
    Subsystem(Subsystem),
    State(EntityId),
    Load(EntityId),
    Wifi(EntityId),
    Alarm(EntityId),
    MoreAlarms,
    Restart(EntityId),
    Firmware(EntityId),
    /// Several devices doing the same thing.
    Devices(&'static str),
}

/// What `Enter` or a tap on a row opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Opens {
    Device(EntityId),
    Alarm(Option<EntityId>),
    Screen(ScreenId),
    /// Ask the controller again.
    Refresh,
}

impl Opens {
    pub(super) fn action(&self) -> Action {
        match self {
            Self::Device(id) => Action::ShowDevice(id.clone()),
            Self::Alarm(id) => Action::ShowAlarms(id.clone()),
            Self::Screen(screen) => Action::SwitchScreen(*screen),
            Self::Refresh => Action::Refresh,
        }
    }

    /// The same for the status bar.
    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Device(_) => "open the device",
            Self::Alarm(Some(_)) => "open the alarm",
            Self::Alarm(None) => "open Alarms",
            Self::Screen(ScreenId::Wifi) => "open WiFi",
            Self::Screen(ScreenId::Events) => "open Events",
            Self::Screen(_) => "open Devices",
            Self::Refresh => "try again",
        }
    }
}

/// One thing worth a look.
#[derive(Debug, Clone)]
pub(super) struct Concern {
    pub(super) topic: Topic,
    pub(super) level: Level,
    pub(super) mark: Mark,
    pub(super) text: String,
    /// Where it is, or what else is known about it.
    pub(super) detail: Option<String>,
    pub(super) since: Option<Timestamp>,
    pub(super) opens: Opens,
}

impl Concern {
    fn new(topic: Topic, level: Level, text: impl Into<String>, opens: Opens) -> Self {
        Self {
            topic,
            level,
            mark: Mark::Level,
            text: text.into(),
            detail: None,
            since: None,
            opens,
        }
    }

    fn about(topic: Topic, level: Level, device: &Device, text: String) -> Self {
        Self::new(topic, level, text, Opens::Device(device.id.clone()))
    }

    fn detail(mut self, detail: Option<String>) -> Self {
        self.detail = detail.filter(|detail| !detail.is_empty());
        self
    }

    fn since(mut self, since: Option<Timestamp>) -> Self {
        self.since = since;
        self
    }

    /// A device's row for the state it is in.
    fn state(device: &Device, level: Level) -> Self {
        let text = format!("{} {}", device_name(device), doing(device.state));
        Self {
            mark: Mark::Device(device.state),
            ..Self::about(Topic::State(device.id.clone()), level, device, text)
        }
    }
}

/// What is known of the controller's alarms.
#[derive(Debug, Default)]
pub(super) struct Alarms {
    /// Those nobody has archived, once they have been read.
    pub(super) active: Option<Vec<Alarm>>,
    /// The last read failed, so `active` may be out of date.
    pub(super) failed: bool,
}

/// The problems found, worst first, and the row `Enter` opens.
#[derive(Debug, Default)]
pub(super) struct Attention {
    pub(super) concerns: Vec<Concern>,
    pub(super) cursor: usize,
    /// Whether the user has moved the cursor. Until then it stays on the
    /// worst problem, whichever that becomes.
    steered: bool,
    /// The first row the last frame drew.
    pub(super) top: Cell<usize>,
}

impl Attention {
    pub(super) fn selected(&self) -> Option<&Concern> {
        self.concerns.get(self.cursor)
    }

    pub(super) fn select(&mut self, row: usize) {
        self.cursor = row.min(self.concerns.len().saturating_sub(1));
        self.steered = true;
    }

    /// Take what a new survey found, keeping a cursor the user placed on
    /// its problem.
    fn replace(&mut self, concerns: Vec<Concern>) {
        let held = self.selected().map(|concern| concern.topic.clone());
        self.concerns = concerns;
        self.cursor = if self.steered {
            let topics = self.concerns.iter().map(|concern| &concern.topic);
            reselect(topics, held.as_ref(), Some(self.cursor)).unwrap_or(0)
        } else {
            0
        };
    }
}

/// How much of the site the list above speaks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Coverage {
    /// Nothing can be said yet.
    Waiting(&'static str),
    /// Everything but this was looked at.
    Except(&'static str),
    Full,
}

/// What makes two alarms the same one raised again.
fn same_alarm(alarm: &Alarm) -> (&str, Option<&MacAddress>) {
    (alarm.message.as_str(), alarm.device_mac.as_ref())
}

fn is_down(state: DeviceState) -> bool {
    matches!(
        state,
        DeviceState::Offline | DeviceState::ConnectionInterrupted | DeviceState::Isolated
    )
}

/// Whether the row that `device` has in the list already says what `alarm`
/// does. A device that is down may have raised the fault that took it down,
/// so only the loss of contact itself goes without saying.
fn explains(device: &Device, alarm: &Alarm) -> bool {
    let message = alarm.message.trim().trim_end_matches('.').to_lowercase();
    if is_down(device.state) {
        let name = device_name(device).to_lowercase();
        let rest = message.strip_prefix(&name).unwrap_or(&message);
        return message.contains("lost contact")
            || matches!(
                rest.trim_start(),
                "disconnected" | "was disconnected" | "is offline" | "went offline"
            );
    }
    device.state == DeviceState::Online
        && device.firmware_updatable
        && alarm.severity == EventSeverity::Info
        && message.contains("firmware")
}

/// What a device that is not online is doing, as the end of a sentence.
fn doing(state: DeviceState) -> &'static str {
    match state {
        DeviceState::Offline => "is offline",
        DeviceState::ConnectionInterrupted => "lost its connection",
        DeviceState::Isolated => "is cut off from the gateway",
        DeviceState::PendingAdoption => "is waiting to be adopted",
        DeviceState::Updating => "is updating",
        DeviceState::GettingReady => "is starting up",
        DeviceState::Adopting => "is being adopted",
        DeviceState::Deleting => "is being removed",
        _ => "is in an unknown state",
    }
}

/// The down device that `device` hangs off, however many hops up, or
/// `device` itself when its own uplink is fine.
fn root<'a>(device: &'a Device, down: &HashMap<&MacAddress, &'a Device>) -> &'a MacAddress {
    let mut at = device;
    for _ in 0..down.len() {
        let above = at.uplink_device_mac.as_ref().and_then(|mac| down.get(mac));
        match above {
            // Two devices that name each other are both their own cause.
            Some(above) if above.mac == device.mac => return &device.mac,
            Some(above) => at = above,
            None => break,
        }
    }
    &at.mac
}

/// A row each while `devices` are few, else one row that names them.
fn gather(
    devices: &[&Arc<Device>],
    most: usize,
    doing: &'static str,
    each: impl Fn(&Device) -> Concern,
) -> Vec<Concern> {
    let rows = devices.iter().map(|device| each(device));
    if devices.len() <= most {
        return rows.collect();
    }
    let names: Vec<&str> = devices.iter().map(|device| device_name(device)).collect();
    rows.take(1)
        .map(|first| Concern {
            topic: Topic::Devices(doing),
            text: format!("{} devices {doing}", devices.len()),
            detail: Some(names.join(", ")),
            since: None,
            opens: Opens::Screen(ScreenId::Devices),
            ..first
        })
        .collect()
}

impl DashboardScreen {
    /// Look the site over again after its data changed.
    pub(super) fn review(&mut self) {
        self.experience = experience::by_access_point(&self.clients);
        let concerns = self.survey(Timestamp::now());
        self.attention.replace(concerns);
    }

    pub(super) fn coverage(&self) -> Coverage {
        if !self.devices_loaded {
            return Coverage::Waiting(self.empty_text("Checking the network\u{2026}"));
        }
        let Some(access) = self.access else {
            return Coverage::Waiting("Checking the network\u{2026}");
        };
        if !access.session {
            Coverage::Except("Alarms and site health need a controller session")
        } else if self.alarms.failed {
            Coverage::Except("Alarms could not be read")
        } else if self.alarms.active.is_none() {
            Coverage::Except("Reading the alarms\u{2026}")
        } else if self.health.failed {
            Coverage::Except("Site health could not be read")
        } else if self.health.reports.is_empty() {
            Coverage::Except("Site health has not been read")
        } else if Subsystem::ALL.map(|subsystem| self.health_state(subsystem))
            == [HealthState::Unknown; 4]
        {
            Coverage::Except("The controller reports no site health")
        } else {
            Coverage::Full
        }
    }

    fn survey(&self, now: Timestamp) -> Vec<Concern> {
        if !self.devices_loaded {
            return Vec::new();
        }
        // Within a level rows keep this order.
        let mut concerns = Vec::new();
        concerns.extend(self.link_concern());
        concerns.extend(self.subsystem_concerns());
        concerns.extend(self.down_devices());
        concerns.extend(self.alarm_concerns());
        concerns.extend(self.overloaded_devices());
        concerns.extend(self.weak_wifi());
        concerns.extend(self.changing_devices());
        concerns.extend(self.restarted_devices(now));
        concerns.extend(self.outdated_devices());
        concerns.sort_by_key(|concern| concern.level);
        concerns
    }

    /// The link to the controller, once there is older data on screen that
    /// it no longer vouches for.
    fn link_concern(&self) -> Option<Concern> {
        let text = match self.link {
            Link::Up => return None,
            Link::Unsteady => "The controller stopped answering",
            Link::Connecting => "Connecting to the controller again",
            Link::Down => "Not connected to the controller",
        };
        Some(
            Concern::new(Topic::Link, Level::Critical, text, Opens::Refresh)
                .detail(Some("everything here is from its last answer".into())),
        )
    }

    fn subsystem_concerns(&self) -> Vec<Concern> {
        // A device that is not online has its own row, which says more than
        // its subsystem's warning does. An outright failure is still news.
        let explained = |subsystem: Subsystem| {
            subsystem.carried_by().is_some_and(|kind| {
                self.devices
                    .iter()
                    .any(|device| device.device_type == kind && device.state != DeviceState::Online)
            })
        };
        Subsystem::ALL
            .into_iter()
            .filter_map(|subsystem| {
                let state = self.health_state(subsystem);
                if state == HealthState::Warning && explained(subsystem) {
                    return None;
                }
                let level = match state {
                    HealthState::Error => Level::Critical,
                    HealthState::Warning => Level::Warning,
                    HealthState::Ok | HealthState::Unknown => return None,
                };
                let text = match (subsystem, state) {
                    (Subsystem::Internet, HealthState::Error) => {
                        "The internet is unreachable".to_owned()
                    }
                    (Subsystem::Internet, _) => "The internet connection is unsteady".to_owned(),
                    (_, HealthState::Error) => format!("{} is failing", subsystem.label()),
                    _ => format!("{} is not healthy", subsystem.label()),
                };
                let opens = match subsystem {
                    Subsystem::Internet => self
                        .gateway()
                        .map_or(Opens::Screen(ScreenId::Devices), |gateway| {
                            Opens::Device(gateway.id.clone())
                        }),
                    Subsystem::Wifi => Opens::Screen(ScreenId::Wifi),
                    Subsystem::Lan => Opens::Screen(ScreenId::Devices),
                    Subsystem::Vpn => Opens::Screen(ScreenId::Events),
                };
                let reason = self
                    .health_reason(subsystem)
                    .unwrap_or_else(|| "the controller gives no reason".into());
                Some(
                    Concern::new(Topic::Subsystem(subsystem), level, text, opens)
                        .detail(Some(reason)),
                )
            })
            .collect()
    }

    fn down_devices(&self) -> Vec<Concern> {
        let down: HashMap<&MacAddress, &Device> = self
            .devices
            .iter()
            .filter(|device| is_down(device.state))
            .map(|device| (&device.mac, &**device))
            .collect();
        let mut behind: HashMap<&MacAddress, usize> = HashMap::new();
        for device in down.values() {
            *behind.entry(root(device, &down)).or_default() += 1;
        }
        let mut roots: Vec<(&Device, usize)> = self
            .devices
            .iter()
            .filter_map(|device| {
                let count = behind.get(&device.mac)?;
                Some((&**device, count - 1))
            })
            .collect();
        roots.sort_by_key(|(_, others)| std::cmp::Reverse(*others));
        roots
            .into_iter()
            .map(|(device, others)| {
                let place = self.place(device);
                let cost = (others > 0).then(|| {
                    format!(
                        "{} behind it offline too",
                        counted(others, "device", "devices")
                    )
                });
                let detail: Vec<String> = cost.into_iter().chain(place).collect();
                Concern::state(device, Level::Critical)
                    .detail(Some(detail.join(", ")))
                    .since(device.last_seen)
            })
            .collect()
    }

    /// Where a device plugs in, so there is somewhere to go and look.
    fn place(&self, device: &Device) -> Option<String> {
        let uplink = device.uplink_device_mac.as_ref()?;
        let above = self.devices.iter().find(|above| &above.mac == uplink)?;
        let name = device_name(above);
        Some(match (device.uplink_port_idx, device.uplink_medium) {
            (_, Some(UplinkMedium::Wireless)) => format!("meshed to {name}"),
            (Some(port), _) => format!("on {name} port {port}"),
            (None, _) => format!("on {name}"),
        })
    }

    /// Alarms no device's own row explains already.
    fn alarm_concerns(&self) -> Vec<Concern> {
        let explained = |alarm: &Alarm| {
            alarm.device_mac.as_ref().is_some_and(|mac| {
                self.devices
                    .iter()
                    .any(|device| device.mac == *mac && explains(device, alarm))
            })
        };
        // Some controllers raise the same alarm again each time it recurs.
        let mut raised: HashMap<(&str, Option<&MacAddress>), usize> = HashMap::new();
        let mut alarms: Vec<&Alarm> = self
            .alarms
            .active
            .iter()
            .flatten()
            .filter(|alarm| !explained(alarm))
            .collect();
        alarms.sort_by_key(|alarm| std::cmp::Reverse((alarm.severity, alarm.timestamp)));
        alarms.retain(|alarm| {
            let times = raised.entry(same_alarm(alarm)).or_default();
            *times += 1;
            *times == 1
        });

        let listed = if alarms.len() > LISTED_ALARMS {
            LISTED_ALARMS - 1
        } else {
            alarms.len()
        };
        let (listed, rest) = alarms.split_at(listed);
        let level = |severity| match severity {
            EventSeverity::Critical | EventSeverity::Error => Level::Critical,
            EventSeverity::Info => Level::Notice,
            _ => Level::Warning,
        };
        let mut concerns: Vec<Concern> = listed
            .iter()
            .map(|alarm| {
                let message = alarm.message.lines().next().unwrap_or_default().trim();
                let message = message.trim_end_matches('.');
                Concern::new(
                    Topic::Alarm(alarm.id.clone()),
                    level(alarm.severity),
                    if message.is_empty() {
                        "An alarm with no description"
                    } else {
                        message
                    },
                    Opens::Alarm(Some(alarm.id.clone())),
                )
                .detail(
                    raised
                        .get(&same_alarm(alarm))
                        .filter(|times| **times > 1)
                        .map(|times| format!("raised {times} times")),
                )
                .since(Some(alarm.timestamp))
            })
            .collect();
        concerns.extend(rest.first().map(|worst| {
            Concern::new(
                Topic::MoreAlarms,
                level(worst.severity),
                format!("{} more alarms", rest.len()),
                Opens::Alarm(None),
            )
        }));
        concerns
    }

    fn online(&self) -> impl Iterator<Item = &Arc<Device>> {
        self.devices
            .iter()
            .filter(|device| device.state == DeviceState::Online)
    }

    fn overloaded_devices(&self) -> Vec<Concern> {
        self.online()
            .filter_map(|device| {
                let (what, pct) = [
                    ("CPU", device.stats.cpu_utilization_pct),
                    ("Memory", device.stats.memory_utilization_pct),
                ]
                .into_iter()
                .find_map(|(what, pct)| Some((what, pct.filter(|pct| *pct >= BUSY_PCT)?)))?;
                let text = format!("{what} on {} is at {pct:.0}%", device_name(device));
                let topic = Topic::Load(device.id.clone());
                Some(Concern::about(topic, Level::Warning, device, text))
            })
            .collect()
    }

    fn weak_wifi(&self) -> Vec<Concern> {
        let mut weak: Vec<_> = self
            .online()
            .filter_map(|ap| Some((ap, self.experience.get(&ap.mac)?)))
            .filter(|(_, held)| held.scored >= SCORED_CLIENTS && held.mean() < experience::GOOD)
            .collect();
        weak.sort_by_key(|(_, held)| held.mean());
        weak.into_iter()
            .map(|(ap, held)| {
                let mean = held.mean();
                let word = if mean < experience::POOR {
                    "poor"
                } else {
                    "only fair"
                };
                let text = format!("WiFi on {} is {word}, {mean}%", device_name(ap));
                let detail = format!(
                    "{} clients, the weakest {} at {}%",
                    held.scored,
                    client_name(&held.weakest),
                    held.weakest_score
                );
                Concern::about(Topic::Wifi(ap.id.clone()), Level::Warning, ap, text)
                    .detail(Some(detail))
            })
            .collect()
    }

    /// Devices between states: updating, starting, waiting for adoption.
    fn changing_devices(&self) -> Vec<Concern> {
        let (waiting, moving): (Vec<_>, Vec<_>) = self
            .devices
            .iter()
            .filter(|device| device.state != DeviceState::Online && !is_down(device.state))
            .partition(|device| device.state == DeviceState::PendingAdoption);
        let row =
            |device: &Device| Concern::state(device, Level::Notice).detail(self.place(device));
        let mut concerns: Vec<Concern> = moving.into_iter().map(|device| row(device)).collect();
        concerns.extend(gather(&waiting, 2, "are waiting to be adopted", row));
        concerns
    }

    fn restarted_devices(&self, now: Timestamp) -> Vec<Concern> {
        let restarted: Vec<_> = self
            .online()
            .filter(|device| {
                device
                    .stats
                    .uptime_secs
                    .is_some_and(|secs| secs < RESTART_NEWS_SECS)
            })
            .collect();
        gather(&restarted, 2, "restarted just now", |device| {
            let up = device.stats.uptime_secs.unwrap_or(0);
            let text = format!("{} restarted", device_name(device));
            let since = now - SignedDuration::from_secs(i64::try_from(up).unwrap_or(0));
            let topic = Topic::Restart(device.id.clone());
            Concern::about(topic, Level::Notice, device, text).since(Some(since))
        })
    }

    fn outdated_devices(&self) -> Vec<Concern> {
        let outdated: Vec<_> = self
            .online()
            .filter(|device| device.firmware_updatable)
            .collect();
        gather(&outdated, 1, "have firmware updates", |device| {
            let text = format!("{} has a firmware update", device_name(device));
            let topic = Topic::Firmware(device.id.clone());
            let running = device.firmware_version.as_deref();
            Concern::about(topic, Level::Notice, device, text)
                .detail(running.map(|version| format!("running {version}")))
        })
    }
}

#[cfg(test)]
mod tests;
