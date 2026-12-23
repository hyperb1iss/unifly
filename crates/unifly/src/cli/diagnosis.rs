//! Read-only client evidence shared by the CLI and terminal dashboard.

use std::collections::BTreeMap;
use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;

use jiff::{SignedDuration, Timestamp};
use serde::{Serialize, Serializer};
use serde_json::Value;
use unifly_api::model::WirelessInfo;
use unifly_api::{
    Client, Controller, CoreError, Device, EntityId, Event, EventHistoryQuery, MacAddress,
};

use crate::sanitizer::Sanitizer;

const ROAM_LIMIT: u32 = 1_000;

#[derive(Debug, Serialize)]
pub(crate) struct Diagnosis {
    pub site: String,
    pub mac: MacAddress,
    #[serde(serialize_with = "unifly_api::model::timestamp::serialize")]
    pub since: Timestamp,
    #[serde(serialize_with = "unifly_api::model::timestamp::serialize")]
    pub observed_at: Timestamp,
    pub current: Option<Current>,
    pub timeline: Vec<Observation>,
    pub unavailable_sources: Vec<String>,
    pub gaps: Vec<Gap>,
    pub conclusion: Conclusion,
}

#[derive(Debug, Serialize)]
pub(crate) struct Current {
    pub name: Option<String>,
    pub addresses: Vec<IpAddr>,
    #[serde(serialize_with = "unifly_api::model::timestamp::optional")]
    pub connected_at: Option<Timestamp>,
    #[serde(flatten)]
    pub link: Link,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_observed_link: Option<Link>,
}

#[derive(Debug, Default, Serialize)]
pub(crate) struct Link {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "unifly_api::model::timestamp::optional")]
    pub observed_at: Option<Timestamp>,
    pub uplink: Option<String>,
    pub via: Option<String>,
    pub switch_port: Option<u32>,
    pub wireless: Option<WirelessInfo>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Observation {
    #[serde(serialize_with = "unifly_api::model::timestamp::serialize")]
    pub timestamp: Timestamp,
    pub source: &'static str,
    pub event_type: String,
    pub client_mac: Option<MacAddress>,
    pub device_mac: Option<MacAddress>,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_ap: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_ap: Option<String>,
    /// The network and signal a roam record carries, for the dashboard.
    /// The report's text and JSON hold them inside `message`.
    #[cfg(feature = "tui")]
    #[serde(skip)]
    pub ssid: Option<String>,
    #[cfg(feature = "tui")]
    #[serde(skip)]
    pub signal_dbm: Option<i32>,
}

/// Something the report cannot say, and why.
#[derive(Debug)]
pub(crate) enum Gap {
    /// A history source could not be read.
    Unread {
        source: &'static str,
        reason: &'static str,
    },
    /// The client's radio and port readings come from an older poll.
    StaleLink { at: Timestamp, link: String },
    /// The last roam on record leads somewhere else than where the client
    /// is now.
    BrokenTrail { last: String, now: String },
    /// Some roam records had no usable time and were left out.
    UndatedRoams,
    /// The controller had more roam records than it returns.
    CappedRoams,
}

impl fmt::Display for Gap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unread { source, reason } => write!(f, "{source} unavailable ({reason})"),
            Self::StaleLink { at, link } => {
                let at = at.strftime("%Y-%m-%d %H:%M:%S");
                write!(f, "Link last observed {at} UTC")?;
                if link.is_empty() {
                    return Ok(());
                }
                write!(f, " · {link}")
            }
            Self::BrokenTrail { last, now } => write!(
                f,
                "Roam history ends at {last}. It does not show how this client reached {now}."
            ),
            Self::UndatedRoams => f.write_str("Roam rows without usable timestamps omitted."),
            Self::CappedRoams => {
                write!(
                    f,
                    "Only the latest {ROAM_LIMIT} roam records were returned."
                )
            }
        }
    }
}

impl Serialize for Gap {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// What the history establishes about the client's disconnects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Conclusion {
    Unexplained,
    /// A disconnect came within 30 seconds of an uplink failure on the
    /// device the client was on.
    AfterUplinkFailure,
}

impl fmt::Display for Conclusion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unexplained => "Insufficient evidence to establish a cause.",
            Self::AfterUplinkFailure => {
                "An uplink failure and a disconnect occurred on the same device within 30 seconds. Cause unconfirmed."
            }
        })
    }
}

impl Serialize for Conclusion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

fn uplink<'a>(
    devices: &'a [Arc<Device>],
    id: Option<&EntityId>,
    mac: Option<&MacAddress>,
) -> Option<&'a Device> {
    devices
        .iter()
        .find(|device| id.map_or_else(|| mac == Some(&device.mac), |id| id == &device.id))
        .map(AsRef::as_ref)
}

fn device_label(device: &Device) -> String {
    device
        .name
        .clone()
        .unwrap_or_else(|| device.mac.to_string())
}

impl Current {
    fn new(client: &Client, devices: &[Arc<Device>]) -> Self {
        let device = uplink(
            devices,
            client.uplink_device_id.as_ref(),
            client.uplink_device_mac.as_ref(),
        );
        let parent = device.and_then(|d| {
            uplink(
                devices,
                d.uplink_device_id.as_ref(),
                d.uplink_device_mac.as_ref(),
            )
        });
        // A fresh Integration ID wins over Session readings from a
        // different AP or switch. Never attach those readings to this one.
        let conflict = client.uplink_device_id.is_some()
            && client
                .uplink_device_mac
                .as_ref()
                .is_some_and(|mac| device.is_none_or(|device| &device.mac != mac));
        let mut link = Link {
            uplink: device.map(device_label).or_else(|| {
                if conflict {
                    None
                } else {
                    client.uplink_device_mac.as_ref().map(ToString::to_string)
                }
            }),
            via: parent.map(device_label),
            ..Link::default()
        };
        let mut last_observed_link = None;
        if !conflict {
            link.switch_port = client.switch_port;
            link.wireless.clone_from(&client.wireless);
            if let Some(at) = client.link_last_observed_at {
                // Integration still reports the attachment by ID. The
                // station's port and radio readings came from an older poll.
                let mut retained = std::mem::take(&mut link);
                if client.uplink_device_id.is_some() {
                    link.uplink = retained.uplink.take();
                    link.via = retained.via.take();
                }
                retained.observed_at = Some(at);
                last_observed_link = Some(retained);
            }
        }
        Self {
            name: client.name.clone().or_else(|| client.hostname.clone()),
            addresses: client.addresses().collect(),
            connected_at: client.connected_at,
            link,
            last_observed_link,
        }
    }

    fn summary(&self) -> String {
        let mut parts: Vec<_> = self.name.iter().cloned().collect();
        parts.extend(self.addresses.first().map(ToString::to_string));
        self.link.append_fields(&mut parts);
        parts.join(" · ")
    }
}

impl Link {
    fn append_fields(&self, parts: &mut Vec<String>) {
        let wifi = self.wireless.as_ref();
        parts.extend(wifi.and_then(|w| w.ssid.clone()));
        if let Some(device) = &self.uplink {
            parts.push(
                self.via
                    .as_ref()
                    .map_or_else(|| device.clone(), |via| format!("{device} via {via}")),
            );
        }
        parts.extend(self.switch_port.map(|n| format!("port {n}")));
        parts.extend(
            wifi.and_then(|w| w.frequency_ghz)
                .map(|v| format!("{v} GHz")),
        );
        parts.extend(wifi.and_then(|w| w.signal_dbm).map(|v| format!("{v} dBm")));
        parts.extend(
            wifi.and_then(|w| w.satisfaction)
                .map(|v| format!("experience {v}")),
        );
    }
}

/// The snapshot identifies the current connection only. The controller
/// scopes both history endpoints to its selected site. Never join by IP.
pub(crate) async fn collect(
    controller: &Controller,
    mac: MacAddress,
    hours: u32,
    sanitizer: Option<&Sanitizer>,
) -> Diagnosis {
    let now = Timestamp::now();
    let clients = controller.clients_snapshot();
    let devices = controller.devices_snapshot();
    let client = clients.iter().find(|c| c.mac == mac);
    let current = client.map(|c| match sanitizer {
        Some(s) => Current::new(&s.sanitize_client(c), &s.sanitize_devices(&devices)),
        None => Current::new(c, &devices),
    });
    let site = sanitizer.map_or_else(
        || controller.config().site.clone(),
        |_| "redacted".to_owned(),
    );
    let query = EventHistoryQuery {
        within_hours: hours,
        limit: u32::MAX,
        until: Some(now),
        ..Default::default()
    };
    let roams = async {
        if MacAddress::try_new(mac.as_str()).is_err() {
            return Err(CoreError::ValidationFailed {
                message: "Missing client MAC".into(),
            });
        }
        controller
            .get_client_roams(mac.as_str(), Some(ROAM_LIMIT))
            .await
    };
    let (events, roams) = tokio::join!(controller.list_events(query), roams);
    let mut report = Diagnosis {
        site,
        mac,
        observed_at: now,
        since: now
            .checked_sub(SignedDuration::from_hours(i64::from(hours)))
            .unwrap_or(Timestamp::UNIX_EPOCH)
            .max(Timestamp::UNIX_EPOCH),
        current,
        timeline: Vec::new(),
        unavailable_sources: Vec::new(),
        gaps: Vec::new(),
        conclusion: Conclusion::Unexplained,
    };
    match events {
        Ok(events) => report.events(&events, sanitizer),
        Err(error) => report.unavailable("events", &error),
    }
    if let Some(s) = sanitizer {
        report.mac = s.sanitize_mac(&report.mac);
    }
    match roams {
        Ok(rows) => report.roams(&rows, sanitizer),
        Err(error) => report.unavailable("roams", &error),
    }
    report.timeline.sort_by_key(|e| e.timestamp);
    if let Some(last) = report
        .current
        .as_ref()
        .and_then(|c| c.last_observed_link.as_ref())
        && let Some(at) = last.observed_at
    {
        let mut parts = Vec::new();
        last.append_fields(&mut parts);
        let link = parts.join(" · ");
        report.gaps.push(Gap::StaleLink { at, link });
        report.unavailable_sources.push("station".into());
    }
    if let Some(current) = report
        .current
        .as_ref()
        .filter(|c| c.link.wireless.is_some())
        && let Some(ap) = &current.link.uplink
        && let Some(last) = report
            .timeline
            .iter()
            .rev()
            .find_map(|row| row.to_ap.as_ref())
        && last != ap
    {
        let (last, now) = (last.clone(), ap.clone());
        report.gaps.push(Gap::BrokenTrail { last, now });
    }
    report
}

impl Diagnosis {
    fn unavailable(&mut self, source: &'static str, error: &CoreError) {
        let reason = match error {
            CoreError::Api {
                status: Some(401 | 403),
                ..
            }
            | CoreError::AuthenticationFailed { .. } => "access denied",
            CoreError::Unsupported { .. } => "requires direct controller access",
            CoreError::ValidationFailed { .. } => "missing client MAC",
            CoreError::ClientNotFound { .. } => "client absent",
            _ => "request failed",
        };
        self.unavailable_sources.push(source.into());
        self.gaps.push(Gap::Unread { source, reason });
    }

    fn events(&mut self, events: &[Event], sanitizer: Option<&Sanitizer>) {
        // Look only in the 30 seconds before a disconnect, not through
        // the entire site history for every affected client.
        let mut failures = BTreeMap::<_, Vec<_>>::new();
        for event in events {
            if event.client_mac.is_none() && event.device_mac.is_some() && uplink_failure(event) {
                failures.entry(event.timestamp).or_default().push(event);
            }
        }
        let target = |e: &Event| e.client_mac.as_ref() == Some(&self.mac);
        let mut incidents = BTreeMap::<_, Vec<_>>::new();
        for event in events.iter().filter(|e| target(e) && disconnect(e)) {
            if let Some(failure) = failures
                .range(prior_window(event))
                .rev()
                .flat_map(|(_, group)| group)
                .find(|e| same_device(e, event))
            {
                incidents
                    .entry(failure.timestamp)
                    .or_default()
                    .push(*failure);
            }
        }
        if !incidents.is_empty() {
            self.conclusion = Conclusion::AfterUplinkFailure;
        }
        for event in events {
            let related = incidents
                .range(prior_window(event))
                .flat_map(|(_, group)| group)
                .any(|failure| {
                    same_device(failure, event)
                        && ((event.timestamp == failure.timestamp && uplink_failure(event))
                            || disconnect(event))
                });
            if target(event) || related {
                let event = sanitizer.map_or_else(|| event.clone(), |s| s.sanitize_event(event));
                self.timeline.push(Observation {
                    timestamp: event.timestamp,
                    source: "events",
                    event_type: event.raw_key.unwrap_or(event.event_type),
                    message: event.message,
                    from_ap: None,
                    to_ap: None,
                    #[cfg(feature = "tui")]
                    ssid: event.ssid,
                    #[cfg(feature = "tui")]
                    signal_dbm: None,
                    client_mac: event.client_mac,
                    device_mac: event.device_mac,
                });
            }
        }
    }

    fn roams(&mut self, rows: &[Value], sanitizer: Option<&Sanitizer>) {
        let mut missing = 0;
        let mut oldest = self.observed_at;
        for row in rows {
            let Some(timestamp) =
                roam_millis(row).and_then(|ms| Timestamp::from_millisecond(ms).ok())
            else {
                missing += 1;
                continue;
            };
            oldest = oldest.min(timestamp);
            if !(self.since..=self.observed_at).contains(&timestamp) {
                continue;
            }
            let clean;
            let row = if let Some(s) = sanitizer {
                clean = s.sanitize_json_value(row);
                &clean
            } else {
                row
            };
            let params = row.get("parameters").unwrap_or(row);
            let from = parameter(params, &["DEVICE_FROM", "from_ap"]);
            let to = parameter(params, &["DEVICE_TO", "to_ap", "ap_mac"]);
            let mut parts = Vec::new();
            parts.extend(from.as_ref().map(|ap| format!("from {ap}")));
            parts.extend(to.as_ref().map(|ap| format!("to {ap}")));
            let ssid = parameter(params, &["WLAN", "ssid"]);
            let signal = parameter(params, &["SIGNAL_STRENGTH", "signal"]);
            parts.extend(ssid.clone());
            parts.extend(signal.as_ref().map(|s| format!("{s} dBm")));
            self.timeline.push(Observation {
                timestamp,
                source: "roams",
                event_type: parameter(row, &["key", "event_type", "eventType", "event"])
                    .unwrap_or_else(|| "connection".into()),
                message: parts.join(" "),
                from_ap: from,
                to_ap: to,
                #[cfg(feature = "tui")]
                ssid,
                #[cfg(feature = "tui")]
                signal_dbm: signal.and_then(|dbm| dbm.parse().ok()),
                client_mac: Some(self.mac.clone()),
                device_mac: None,
            });
        }
        if missing != 0 && missing == rows.len() {
            self.unavailable_sources.push("roams".into());
            self.gaps.push(Gap::Unread {
                source: "roams",
                reason: "no usable timestamps",
            });
        } else if missing != 0 {
            self.gaps.push(Gap::UndatedRoams);
        }
        if u32::try_from(rows.len()).is_ok_and(|n| n >= ROAM_LIMIT) && oldest > self.since {
            self.gaps.push(Gap::CappedRoams);
        }
    }

    pub(crate) fn lines(&self) -> Vec<String> {
        let mut lines = vec![
            format!("{} · site {}", self.mac, self.site),
            format!(
                "Now · {}",
                self.current
                    .as_ref()
                    .map_or_else(|| "absent from connected clients".into(), Current::summary)
            ),
            format!(
                "History · {} to {} UTC",
                self.since.strftime("%Y-%m-%d %H:%M"),
                self.observed_at.strftime("%Y-%m-%d %H:%M")
            ),
        ];
        lines.extend(self.gaps.iter().map(ToString::to_string));
        if self.timeline.is_empty() && self.unavailable_sources.is_empty() {
            lines.push("No matching records in the returned history.".into());
        }
        for item in &self.timeline {
            let peer = item
                .client_mac
                .as_ref()
                .filter(|m| *m != &self.mac)
                .map_or_else(String::new, |m| format!(" {m}"));
            let device = item
                .device_mac
                .as_ref()
                .filter(|_| {
                    item.client_mac.as_ref() != Some(&self.mac) || disconnect_key(&item.event_type)
                })
                .map_or_else(String::new, |mac| format!(" [{mac}]"));
            lines.push(format!(
                "{} · {} · {}{peer} {}{device}",
                item.timestamp.strftime("%m-%d %H:%M:%S"),
                item.source,
                item.event_type,
                item.message
            ));
        }
        lines.push(self.conclusion.to_string());
        if self
            .current
            .as_ref()
            .is_some_and(|c| c.link.wireless.is_some())
        {
            lines.push("Current signal cannot explain an earlier disconnect.".into());
        }
        lines
    }
}

fn prior_window(event: &Event) -> std::ops::RangeInclusive<Timestamp> {
    event
        .timestamp
        .checked_sub(SignedDuration::from_secs(30))
        .unwrap_or(Timestamp::MIN)..=event.timestamp
}

fn same_device(a: &Event, b: &Event) -> bool {
    a.site_id == b.site_id && a.device_mac == b.device_mac
}

fn disconnect(e: &Event) -> bool {
    e.client_mac.is_some() && disconnect_key(e.raw_key.as_ref().unwrap_or(&e.event_type))
}

fn disconnect_key(key: &str) -> bool {
    matches!(
        key.to_ascii_uppercase().as_str(),
        "CLIENT_DISCONNECTED_WIRELESS"
            | "CLIENT_DISCONNECTED"
            | "EVT_WU_DISCONNECTED"
            | "DISCONNECTED"
    )
}

fn uplink_failure(e: &Event) -> bool {
    let key = e
        .raw_key
        .as_ref()
        .unwrap_or(&e.event_type)
        .to_ascii_lowercase();
    key.contains("uplink")
        && ["failed", "failure", "down", "lost", "disconnected"]
            .iter()
            .any(|word| key.ends_with(word))
}

/// The controller stamps some logs in seconds and some in milliseconds.
fn epoch_millis(timestamp: i64) -> i64 {
    if timestamp > 1_000_000_000_000 {
        timestamp
    } else {
        timestamp.saturating_mul(1000)
    }
}

/// A log parameter, which the controller nests as `{ "name": value }`.
/// An empty value counts as missing.
pub(crate) fn parameter(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        let found = value.get(key)?;
        let found = found.get("name").unwrap_or(found);
        let text = match found {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            _ => return None,
        };
        (!text.is_empty()).then_some(text)
    })
}

pub(crate) fn roam_millis(event: &Value) -> Option<i64> {
    ["timestamp", "time"]
        .iter()
        .find_map(|key| event.get(key).and_then(Value::as_i64))
        .map(epoch_millis)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> Diagnosis {
        let observed_at = Timestamp::from_second(1_800_000_000).expect("fixture timestamp");
        Diagnosis {
            site: "studio".into(),
            mac: MacAddress::new("02:00:00:00:00:01"),
            since: observed_at - SignedDuration::from_hours(24),
            observed_at,
            current: None,
            timeline: vec![],
            unavailable_sources: vec![],
            gaps: vec![],
            conclusion: Conclusion::Unexplained,
        }
    }

    #[test]
    fn diagnosis_keeps_only_related_disconnects_after_the_same_device_failure() {
        let mut report = fixture();
        let record = |offset: i64, client, ap, site: &str| -> Event {
            let key = if client == 0 {
                "DEVICE_UPLINK_FAILED"
            } else {
                "CLIENT_DISCONNECTED_WIRELESS"
            };
            serde_json::from_value(json!({
                "timestamp":report.observed_at - SignedDuration::from_secs(60-offset),
                "category":"Device","severity":"Warning","event_type":key,
                "message":"link changed", "device_mac":format!("02:00:00:00:10:{ap:02}"),
                "site_id":site, "client_mac":(client!=0).then(||format!("02:00:00:00:00:{client:02}"))
            })).expect("event")
        };
        let mut rows = vec![
            record(0, 0, 1, "a"),
            record(1, 8, 2, "a"),
            record(1, 8, 1, "b"),
            record(-1, 8, 1, "a"),
            record(31, 8, 1, "a"),
        ];
        for n in 1..=7 {
            rows.push(record(5, n, 1, "a"));
        }
        report.events(&rows, None);
        assert_eq!(report.timeline.len(), 8);
        assert_eq!(report.conclusion, Conclusion::AfterUplinkFailure);
        assert!(report.timeline.iter().all(|e| {
            e.client_mac
                .as_ref()
                .is_none_or(|m| !m.as_str().ends_with(":08"))
        }));
    }

    #[test]
    fn diagnosis_offline_preserves_roams_when_site_events_are_denied() {
        let mut report = fixture();
        report.unavailable(
            "events",
            &CoreError::Api {
                message: "sensitive detail".into(),
                code: None,
                status: Some(403),
            },
        );
        report.roams(&[
            json!({"timestamp":report.since.as_second()-1}),
            json!({"timestamp":report.observed_at.as_millisecond()+1}),
            json!({"time":report.since.as_second(),"key":"CLIENT_ROAMED","from_ap":"east","to_ap":"west"})
        ],None);
        let json = serde_json::to_value(&report).expect("serialize");
        assert!(json["current"].is_null());
        assert_eq!(json["unavailable_sources"], json!(["events"]));
        assert_eq!(report.timeline.len(), 1);
        assert_eq!(json["timeline"][0]["client_mac"], json["mac"]);
        assert_eq!(json["timeline"][0]["to_ap"], "west");
        assert!(!json.to_string().contains("sensitive"));
        assert!(report.lines().join(" ").contains("access denied"));
    }

    #[tokio::test]
    async fn diagnosis_uses_the_integration_uplink_and_separates_retained_signal() {
        let controller = Controller::demo(unifly_api::DemoFleetOptions::with_seed(42));
        controller.connect_inventory().await.expect("inventory");
        let devices = controller.devices_snapshot();
        let mut client = controller
            .clients_snapshot()
            .iter()
            .find(|c| {
                c.name.as_deref() == Some("mbp-edit-13")
                    || c.hostname.as_deref() == Some("mbp-edit-13")
            })
            .expect("demo client")
            .as_ref()
            .clone();
        let ap = |name: &str| {
            devices
                .iter()
                .find(|d| d.name.as_deref() == Some(name))
                .expect("demo AP")
        };
        client.uplink_device_id = Some(ap("ap-beacon").id.clone());
        client.uplink_device_mac = Some(ap("ap-gallery").mac.clone());
        let moved = Current::new(&client, &devices);
        assert_eq!(moved.link.uplink.as_deref(), Some("ap-beacon"));
        assert!(moved.link.wireless.is_none());
        client.uplink_device_mac = Some(ap("ap-beacon").mac.clone());
        client.link_last_observed_at = Some(Timestamp::now() - SignedDuration::from_mins(7));
        let retained = Current::new(&client, &devices);
        let json = serde_json::to_value(&retained).expect("report");
        assert_eq!(json["uplink"], "ap-beacon");
        assert!(json["wireless"].is_null());
        assert_eq!(json["last_observed_link"]["wireless"]["signal_dbm"], -45);
        assert!(!retained.summary().contains("dBm"));
        controller.disconnect().await;
    }

    #[test]
    fn diagnosis_ipv6_only_keeps_the_current_address() {
        let client:Client = serde_json::from_value::<unifly_api::integration_types::ClientResponse>(json!({
            "id":"f7c944bb-676c-47ab-b29d-74c556191106", "name":"studio", "type":"WIRED",
            "macAddress":"02:00:00:00:00:01", "ipAddress":"2001:db8::1","access":{"type":"DEFAULT"}
        })).expect("client").into();
        let current = Current::new(&client, &[]);
        assert!(current.summary().contains("2001:db8::1"));
    }

    const SITE: &str = "550e8400-e29b-41d4-a716-446655440000";

    const AP_EAST: &str = "02:00:00:00:10:01";

    /// A controller with one client on `ap-east`, an empty event log, and
    /// this roam history. The station list was read on `station_ap`.
    async fn studio(server: &wiremock::MockServer, station_ap: &str, roams: Value) -> Controller {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, ResponseTemplate};

        let list = |items: Value| {
            let count = items.as_array().map_or(0, Vec::len);
            json!({"offset":0, "limit":200, "count":count, "totalCount":count, "data":items})
        };
        let inventory = |name: &str| format!("/proxy/network/integration/v1/sites/{SITE}/{name}");
        let legacy = |rows: Value| json!({"meta":{"rc":"ok"}, "data":rows});
        for (verb, route, body) in [
            (
                "GET",
                "/proxy/network/integration/v1/sites".to_owned(),
                list(json!([
                    {"id":SITE, "internalReference":"default", "name":"Default"}
                ])),
            ),
            (
                "GET",
                inventory("devices"),
                list(json!([{
                    "id":"550e8400-e29b-41d4-a716-446655440010", "name":"ap-east", "model":"U7 Pro",
                    "macAddress":AP_EAST, "ipAddress":"10.0.0.10", "state":"ONLINE",
                    "supported":true, "firmwareUpdatable":false, "features":["accessPoint"], "interfaces":["radios"]
                }])),
            ),
            (
                "GET",
                inventory("clients"),
                list(json!([{
                    "id":"550e8400-e29b-41d4-a716-446655440020", "name":"laptop", "type":"WIRELESS",
                    "macAddress":"02:00:00:00:00:01", "ipAddress":"10.0.0.20",
                    "uplinkDeviceId":"550e8400-e29b-41d4-a716-446655440010",
                    "access":{"type":"DEFAULT"}
                }])),
            ),
            ("GET", inventory("networks"), list(json!([]))),
            ("GET", inventory("wifi/broadcasts"), list(json!([]))),
            ("GET", inventory("traffic-matching-lists"), list(json!([]))),
            (
                "GET",
                "/proxy/network/api/s/default/stat/sta".to_owned(),
                legacy(json!([{
                    "_id":"laptop", "mac":"02:00:00:00:00:01", "ip":"10.0.0.20", "hostname":"laptop",
                    "ap_mac":station_ap, "bssid":station_ap, "essid":"Studio", "signal":-52,
                    "channel":36, "is_wired":false
                }])),
            ),
            (
                "POST",
                "/proxy/network/v2/api/site/default/system-log/all".to_owned(),
                json!({
                    "data":[], "page_number":0, "total_page_count":0, "total_element_count":0
                }),
            ),
            (
                "GET",
                "/proxy/network/v2/api/site/default/system-log/client-connection/02:00:00:00:00:01"
                    .to_owned(),
                roams,
            ),
        ] {
            Mock::given(method(verb))
                .and(path(route))
                .respond_with(ResponseTemplate::new(200).set_body_json(body))
                .mount(server)
                .await;
        }
        Mock::given(method("GET"))
            .and(path("/api/auth/login"))
            .respond_with(ResponseTemplate::new(401))
            .mount(server)
            .await;
        let controller = Controller::new(unifly_api::ControllerConfig {
            url: server.uri().parse().expect("mock server URL"),
            auth: unifly_api::AuthCredentials::ApiKey("test-key".to_owned().into()),
            site: "default".into(),
            websocket_enabled: false,
            refresh_interval_secs: 0,
            polling_interval_secs: 0,
            ..unifly_api::ControllerConfig::default()
        });
        controller.connect_inventory().await.expect("inventory");
        controller
    }

    /// While a client roams, the station list can still be the old access
    /// point's when Integration already names the new one.
    #[tokio::test]
    async fn a_reading_from_the_ap_a_client_left_is_not_the_new_ones() {
        for (station_ap, summary) in [
            (
                AP_EAST,
                "laptop · 10.0.0.20 · Studio · ap-east · 5 GHz · -52 dBm",
            ),
            ("02:00:00:00:10:02", "laptop · 10.0.0.20 · Studio · ap-east"),
        ] {
            let server = wiremock::MockServer::start().await;
            let controller = studio(&server, station_ap, json!([])).await;
            let mac = MacAddress::new("02:00:00:00:00:01");
            let report = collect(&controller, mac, 24, None).await;
            let current = report.current.as_ref().expect("connected");
            assert_eq!(current.summary(), summary);
            controller.disconnect().await;
        }
    }

    #[tokio::test]
    async fn a_trail_that_ends_at_another_ap_is_reported_as_broken() {
        for (last_stop, broken) in [("ap-west", true), ("ap-east", false)] {
            let server = wiremock::MockServer::start().await;
            let hour = |ago: i64| (Timestamp::now() - SignedDuration::from_hours(ago)).as_second();
            // Newest first, as the controller lists them.
            let roams = json!([
                {"timestamp":hour(1), "key":"CLIENT_ROAMED", "parameters":{
                    "DEVICE_FROM":{"name":"ap-north"}, "DEVICE_TO":{"name":last_stop}}},
                {"timestamp":hour(2), "key":"CLIENT_ROAMED", "parameters":{
                    "DEVICE_FROM":{"name":"ap-east"}, "DEVICE_TO":{"name":"ap-north"}}},
            ]);
            let controller = studio(&server, AP_EAST, roams).await;
            let mac = MacAddress::new("02:00:00:00:00:01");
            let report = collect(&controller, mac, 24, None).await;

            let current = report.current.as_ref().expect("connected");
            assert_eq!(current.link.uplink.as_deref(), Some("ap-east"));
            assert_eq!(report.unavailable_sources, Vec::<String>::new());
            assert_eq!(report.timeline.len(), 2);
            let gaps: Vec<String> = report.gaps.iter().map(ToString::to_string).collect();
            let expected = "Roam history ends at ap-west. \
                            It does not show how this client reached ap-east.";
            assert_eq!(gaps, if broken { vec![expected] } else { vec![] });
            assert_eq!(report.lines().contains(&expected.to_owned()), broken);
            controller.disconnect().await;
        }
    }
}
