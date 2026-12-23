//! The connection history of every wireless client.
//!
//! A controller writes a client's connects, roams, and disconnects to the
//! site's event log and to the client's own connection log. Both come from
//! one walk here, so they agree with each other, with how long the client
//! has been connected, and with the access point it is on now.

use std::collections::HashMap;

use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use super::clients::radio_for;
use super::history::event;
use super::{AP_BASE, DemoClient, Fleet};
use crate::demo::catalog::OFFLINE_AP;
use crate::demo::rng::{DemoRng, from_i64, from_u64, to_u64};
use crate::model::{Client, ClientType, Device, Event, EventCategory, EventSeverity, MacAddress};

/// Connection log rows by client, oldest first.
pub(crate) type ConnectionLogs = HashMap<MacAddress, Vec<Value>>;

/// Moments at which something happened to a client, by its index in
/// [`Fleet::clients`].
pub(super) type Moments = HashMap<usize, Vec<Timestamp>>;

/// When the client with the worst signal lost its connection, in minutes
/// before launch.
const WEAK_LINK_DROPS: [i64; 3] = [1_890, 560, 205];

/// What happened to a client, with access points as device indices.
#[derive(Debug, Clone, Copy)]
enum Step {
    Connected { to: usize },
    Roamed { from: usize, to: usize },
    Disconnected { from: usize },
}

impl Step {
    const fn ends(self) -> (Option<usize>, Option<usize>) {
        match self {
            Self::Connected { to } => (None, Some(to)),
            Self::Roamed { from, to } => (Some(from), Some(to)),
            Self::Disconnected { from } => (Some(from), None),
        }
    }
}

/// Give every roaming client a history through its `moments`, and the one
/// with the worst signal a few drops. Returns the event log's side of it and
/// leaves the client's side in [`Fleet::connection_logs`].
pub(super) fn build(fleet: &mut Fleet, rng: &mut DemoRng, mut moments: Moments) -> Vec<Event> {
    let weakest = (0..fleet.clients.len())
        .filter(|index| !fleet.clients[*index].mobile)
        .filter(|index| fleet.clients[*index].client.wireless.is_some())
        .min_by_key(|index| fleet.clients[*index].signal_base);
    let mut events = Vec::new();
    for index in 0..fleet.clients.len() {
        let demo = &fleet.clients[index];
        let Some(on) = access_point(fleet, &demo.client) else {
            continue;
        };
        let steps = if Some(index) == weakest {
            drops(rng, fleet.anchor, on)
        } else if demo.mobile {
            let since = demo.client.connected_at.unwrap_or(fleet.anchor);
            walk(
                rng,
                fleet,
                on,
                since,
                moments.remove(&index).unwrap_or_default(),
            )
        } else {
            continue;
        };
        if let Some((since, _)) = steps
            .iter()
            .rfind(|(_, step)| matches!(step, Step::Connected { .. }))
        {
            connect_since(&mut fleet.clients[index].client, *since, fleet.anchor);
        }
        let demo = &fleet.clients[index];
        let mut log = Vec::with_capacity(steps.len());
        for (at, step) in steps {
            log.push(log_row(rng, fleet, demo, at, step));
            events.push(log_event(rng, fleet, &demo.client, at, step));
        }
        let mac = demo.client.mac.clone();
        fleet.connection_logs.insert(mac, log);
    }
    events
}

fn access_point(fleet: &Fleet, client: &Client) -> Option<usize> {
    if client.client_type != ClientType::Wireless {
        return None;
    }
    let mac = client.uplink_device_mac.as_ref()?;
    fleet.devices.iter().position(|device| &device.mac == mac)
}

/// Step back in time from where the client is now: roams since it
/// connected at `since`, and whole visits before that.
fn walk(
    rng: &mut DemoRng,
    fleet: &Fleet,
    now_on: usize,
    since: Timestamp,
    mut moments: Vec<Timestamp>,
) -> Vec<(Timestamp, Step)> {
    let aps: Vec<usize> = (AP_BASE..fleet.devices.len())
        .filter(|index| *index != AP_BASE + OFFLINE_AP)
        .collect();
    moments.push(since);
    moments.sort_unstable();
    let mut on = Some(now_on);
    let mut steps: Vec<_> = moments
        .into_iter()
        .rev()
        .map(|at| {
            let elsewhere: Vec<usize> = aps.iter().copied().filter(|ap| Some(*ap) != on).collect();
            let other = rng.pick(&elsewhere).copied().unwrap_or(now_on);
            let stays = at > since || (at < since && rng.chance(0.4));
            let step = match on {
                Some(to) if stays => Step::Roamed { from: other, to },
                Some(to) => Step::Connected { to },
                None => Step::Disconnected { from: other },
            };
            on = step.ends().0;
            (at, step)
        })
        .collect();
    steps.reverse();
    steps
}

/// A client that keeps losing the same access point and finding it again.
fn drops(rng: &mut DemoRng, anchor: Timestamp, on: usize) -> Vec<(Timestamp, Step)> {
    WEAK_LINK_DROPS
        .into_iter()
        .flat_map(|minutes| {
            let lost = anchor - SignedDuration::from_mins(minutes);
            let away = i64::try_from(rng.range(70, 400)).unwrap_or(120);
            let back = lost + SignedDuration::from_secs(away);
            [
                (lost, Step::Disconnected { from: on }),
                (back, Step::Connected { to: on }),
            ]
        })
        .collect()
}

/// Start the client's session at `since`, with totals to match its length.
fn connect_since(client: &mut Client, since: Timestamp, anchor: Timestamp) {
    let length = |from: Timestamp| from_i64((anchor - from).as_secs().max(1));
    let ratio = client
        .connected_at
        .map_or(1.0, |before| length(since) / length(before));
    for total in [&mut client.tx_bytes, &mut client.rx_bytes] {
        *total = total.map(|bytes| to_u64(from_u64(bytes) * ratio));
    }
    client.connected_at = Some(since);
}

fn name(device: &Device) -> &str {
    device.name.as_deref().unwrap_or_default()
}

fn log_event(
    rng: &mut DemoRng,
    fleet: &Fleet,
    client: &Client,
    at: Timestamp,
    step: Step,
) -> Event {
    let mac = client.mac.as_str();
    let label = client
        .name
        .as_deref()
        .or(client.hostname.as_deref())
        .unwrap_or(mac);
    let ap = |index: usize| name(&fleet.devices[index]);
    let (key, message, at_ap) = match step {
        Step::Connected { to } => {
            let ssid = client
                .wireless
                .as_ref()
                .and_then(|wireless| wireless.ssid.as_deref())
                .unwrap_or_default();
            let message = format!("{label} connected to \"{ssid}\" on {}", ap(to));
            ("EVT_WU_Connected", message, to)
        }
        Step::Roamed { from, to } => {
            let message = format!("{label} roamed from {} to {}", ap(from), ap(to));
            ("EVT_WU_Roam", message, to)
        }
        Step::Disconnected { from } => {
            let message = format!("{label} disconnected from {}", ap(from));
            ("EVT_WU_Disconnected", message, from)
        }
    };
    let kind = (EventCategory::Client, EventSeverity::Info);
    let mut event = event(rng, fleet, at, kind, key, message);
    event.client_mac = Some(client.mac.clone());
    event.device_mac = Some(fleet.devices[at_ap].mac.clone());
    event
}

fn log_row(
    rng: &mut DemoRng,
    fleet: &Fleet,
    demo: &DemoClient,
    at: Timestamp,
    step: Step,
) -> Value {
    let (from, to) = step.ends();
    let place = |index: Option<usize>| index.map(|index| &fleet.devices[index]);
    let wireless = demo.client.wireless.as_ref();
    // The access point of that time may lack the band the client is on now.
    let radio = place(to.or(from))
        .zip(wireless.and_then(|wireless| wireless.frequency_ghz))
        .and_then(|(ap, band)| radio_for(ap, band));
    // One that never leaves its access point reads much the same each time.
    let signal = if demo.mobile {
        -i32::try_from(rng.range(44, 74)).unwrap_or(60)
    } else {
        demo.signal_base - i32::try_from(rng.range(0, 4)).unwrap_or(0)
    };
    row(
        at,
        (place(from).map(name), place(to).map(name)),
        &Reading {
            frequency: radio.map(|radio| radio.frequency_ghz),
            channel: radio.and_then(|radio| radio.channel),
            signal: Some(signal),
            ssid: wireless.and_then(|wireless| wireless.ssid.as_deref()),
        },
    )
}

/// A radio's band as the connection log writes it.
fn band(frequency_ghz: f32) -> &'static str {
    match frequency_ghz {
        frequency if frequency > 5.5 => "6g",
        frequency if frequency > 4.5 => "5g",
        _ => "2.4g",
    }
}

/// The radio side of a connection log row.
pub(crate) struct Reading<'a> {
    pub(crate) frequency: Option<f32>,
    pub(crate) channel: Option<u32>,
    pub(crate) signal: Option<i32>,
    pub(crate) ssid: Option<&'a str>,
}

/// One `system-log/client-connection` row, with the access points a client
/// left and reached.
pub(crate) fn row(
    at: Timestamp,
    (from, to): (Option<&str>, Option<&str>),
    reading: &Reading<'_>,
) -> Value {
    let (key, label) = match (from, to) {
        (Some(_), Some(_)) => ("CLIENT_ROAMED", "Roamed"),
        (Some(_), None) => ("CLIENT_DISCONNECTED_WIRELESS", "Disconnected"),
        _ => ("CLIENT_CONNECTED_WIRELESS", "Connected"),
    };
    json!({
        "key": key,
        "event_type": label,
        "timestamp": at.as_millisecond(),
        "parameters": {
            "DEVICE_FROM": { "name": from.unwrap_or_default() },
            "DEVICE_TO": { "name": to.unwrap_or_default() },
            "SIGNAL_STRENGTH": { "name": reading.signal.unwrap_or(-60).to_string() },
            "RADIO_BAND": { "name": reading.frequency.map(band).unwrap_or_default() },
            "CHANNEL": { "name": reading.channel.map(|channel| channel.to_string()).unwrap_or_default() },
            "WLAN": { "name": reading.ssid.unwrap_or_default() },
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end<'a>(row: &'a Value, side: &str) -> Option<&'a str> {
        row["parameters"][side]["name"]
            .as_str()
            .filter(|name| !name.is_empty())
    }

    #[test]
    fn every_history_is_unbroken_and_ends_where_the_client_is() {
        let anchor: Timestamp = "2026-06-11T21:30:00Z".parse().expect("anchor");
        for seed in [7, 42, 1_234] {
            let fleet = Fleet::generate(seed, anchor);
            assert!(fleet.connection_logs.len() > 50);
            for demo in &fleet.clients {
                let client = &demo.client;
                let Some(log) = fleet.connection_logs.get(&client.mac) else {
                    assert!(!demo.mobile, "{:?} roams without a history", client.name);
                    continue;
                };
                for pair in log.windows(2) {
                    assert_eq!(end(&pair[0], "DEVICE_TO"), end(&pair[1], "DEVICE_FROM"));
                    assert!(pair[0]["timestamp"].as_i64() < pair[1]["timestamp"].as_i64());
                }
                let on = access_point(&fleet, client).map(|ap| name(&fleet.devices[ap]));
                assert_eq!(log.last().and_then(|row| end(row, "DEVICE_TO")), on);
                let since = log
                    .iter()
                    .rfind(|row| row["event_type"] == "Connected")
                    .and_then(|row| row["timestamp"].as_i64());
                let connected_at = client.connected_at.map(Timestamp::as_millisecond);
                assert_eq!(since, connected_at);

                let events: Vec<i64> = fleet
                    .events
                    .iter()
                    .filter(|event| event.client_mac.as_ref() == Some(&client.mac))
                    .map(|event| event.timestamp.as_millisecond())
                    .collect();
                let rows: Vec<i64> = log
                    .iter()
                    .filter_map(|row| row["timestamp"].as_i64())
                    .collect();
                assert_eq!(events, rows, "both logs hold the same moments");
            }
        }
    }

    /// Access points differ in their bands: an outdoor one has no 6 GHz
    /// radio for a laptop that is on 6 GHz elsewhere now.
    #[test]
    fn every_connection_is_on_a_radio_its_access_point_has() {
        let anchor: Timestamp = "2026-06-11T21:30:00Z".parse().expect("anchor");
        for seed in [7, 42, 1_234] {
            let fleet = Fleet::generate(seed, anchor);
            for row in fleet.connection_logs.values().flatten() {
                let on = end(row, "DEVICE_TO").or(end(row, "DEVICE_FROM"));
                let ap = fleet.devices.iter().find(|ap| Some(name(ap)) == on);
                let radios = &ap.expect("a known access point").radios;
                let has_it = radios.iter().any(|radio| {
                    let channel = radio.channel.map(|channel| channel.to_string());
                    end(row, "RADIO_BAND") == Some(band(radio.frequency_ghz))
                        && end(row, "CHANNEL") == channel.as_deref()
                });
                assert!(has_it, "{on:?} has no such radio: {row}");
            }
        }
    }
}
