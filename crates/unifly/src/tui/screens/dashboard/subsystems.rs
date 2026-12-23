//! The site's subsystems as the controller's health report describes them:
//! their state, and why one is not ok when the report says.

use std::sync::Arc;

use unifly_api::{DeviceType, HealthSummary};

use super::DashboardScreen;

/// The last site health report the controller gave.
#[derive(Debug, Default)]
pub(super) struct Health {
    pub(super) reports: Arc<Vec<HealthSummary>>,
    /// The last refresh could not read it, so `reports` may be out of
    /// date.
    pub(super) failed: bool,
}

/// What a person calls the parts of a network. The controller reports the
/// first as two subsystems: the WAN link and the internet beyond it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Subsystem {
    Internet,
    Wifi,
    Lan,
    Vpn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum HealthState {
    /// Not reported, or reported as unknown.
    Unknown,
    Ok,
    Warning,
    Error,
}

impl Subsystem {
    pub(super) const ALL: [Self; 4] = [Self::Internet, Self::Wifi, Self::Lan, Self::Vpn];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Internet => "Internet",
            Self::Wifi => "WiFi",
            Self::Lan => "LAN",
            Self::Vpn => "VPN",
        }
    }

    /// The names the health report files it under.
    fn reported_as(self) -> &'static [&'static str] {
        match self {
            Self::Internet => &["wan", "www"],
            Self::Wifi => &["wlan"],
            Self::Lan => &["lan"],
            Self::Vpn => &["vpn"],
        }
    }

    /// The kind of device that carries it.
    pub(super) fn carried_by(self) -> Option<DeviceType> {
        match self {
            Self::Internet => Some(DeviceType::Gateway),
            Self::Wifi => Some(DeviceType::AccessPoint),
            Self::Lan => Some(DeviceType::Switch),
            Self::Vpn => None,
        }
    }
}

fn state_of(health: &HealthSummary) -> HealthState {
    match health.status.as_str() {
        "ok" => HealthState::Ok,
        "warn" | "warning" => HealthState::Warning,
        "error" => HealthState::Error,
        _ => HealthState::Unknown,
    }
}

/// `count` of a thing, in the singular or the plural.
pub(super) fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// A count out of a health report's fields, which hold it as a number or
/// leave it out.
fn field(health: &HealthSummary, key: &str) -> Option<usize> {
    health
        .extra
        .get(key)
        .and_then(serde_json::Value::as_u64)
        .and_then(|count| usize::try_from(count).ok())
}

impl DashboardScreen {
    pub(super) fn report(&self, name: &str) -> Option<&HealthSummary> {
        self.health
            .reports
            .iter()
            .find(|health| health.subsystem == name)
    }

    /// The worst state among the reports that make up `subsystem`.
    pub(super) fn health_state(&self, subsystem: Subsystem) -> HealthState {
        subsystem
            .reported_as()
            .iter()
            .filter_map(|name| self.report(name))
            .map(state_of)
            .max()
            .unwrap_or(HealthState::Unknown)
    }

    /// Why `subsystem` is not ok, as far as its report says.
    pub(super) fn health_reason(&self, subsystem: Subsystem) -> Option<String> {
        if self.health_state(subsystem) <= HealthState::Ok {
            return None;
        }
        match subsystem {
            Subsystem::Internet => self.internet_reason(),
            Subsystem::Wifi => self.missing_devices("wlan", "AP", "APs"),
            Subsystem::Lan => self.missing_devices("lan", "switch", "switches"),
            Subsystem::Vpn => field(self.report("vpn")?, "site_to_site_num_inactive")
                .filter(|down| *down > 0)
                .map(|down| format!("{} down", counted(down, "tunnel", "tunnels"))),
        }
    }

    fn internet_reason(&self) -> Option<String> {
        let wan = self.report("wan");
        let link = wan.map_or(HealthState::Unknown, state_of);
        if link > HealthState::Ok {
            if let Some(reason) = self.missing_devices("wan", "gateway", "gateways") {
                return Some(reason);
            }
            let unaddressed = wan.is_some_and(|wan| {
                wan.extra.get("wan_ip").is_some()
                    && wan.wan_ip.as_deref().is_none_or(|ip| ip.trim().is_empty())
            });
            return unaddressed.then(|| "the WAN has no address".to_owned());
        }
        if let Some(drops) = self
            .report("www")
            .and_then(|www| field(www, "drops"))
            .filter(|drops| *drops > 0)
        {
            return Some(format!("dropped {}", counted(drops, "time", "times")));
        }
        let cut_off = self
            .report("www")
            .is_some_and(|www| state_of(www) == HealthState::Error);
        (cut_off && link == HealthState::Ok)
            .then(|| "the WAN link is up, nothing past it answers".to_owned())
    }

    /// The devices a report counts as offline or not adopted yet.
    fn missing_devices(&self, report: &str, one: &str, many: &str) -> Option<String> {
        let health = self.report(report)?;
        let present = |key: &str| field(health, key).filter(|count| *count > 0);
        if let Some(down) = present("num_disconnected") {
            let adopted = health
                .num_adopted
                .and_then(|count| usize::try_from(count).ok())
                .filter(|adopted| *adopted >= down);
            return Some(match adopted {
                Some(adopted) => {
                    format!("{down} of {} offline", counted(adopted, one, many))
                }
                None => format!("{} offline", counted(down, one, many)),
            });
        }
        present("num_pending").map(|waiting| format!("{} to adopt", counted(waiting, one, many)))
    }
}
