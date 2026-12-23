use jiff::Timestamp;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::command::CommandEnvelope;
use crate::model::MacAddress;
use crate::model::common::Bandwidth;
use crate::store::DataStore;
use crate::websocket::{DeviceSync, NumOrStr};

use super::Controller;
use crate::convert::{parse_ipv6_list, parse_wan_ipv6, whole_rate};

/// Apply a `device:sync` WebSocket message to the DataStore.
///
/// Merges CPU, memory, load averages, uptime, client count, and uplink
/// bandwidth into the existing device (looked up by MAC) without clobbering
/// Integration API fields. Callers batch several of these under one
/// [`EntityCollection::begin_batch`](crate::store::EntityCollection::begin_batch)
/// so a burst of frames publishes a single snapshot.
#[allow(clippy::cast_precision_loss)]
pub(super) fn apply_device_sync(store: &DataStore, data: &DeviceSync) {
    let Some(mac_str) = data.mac.as_deref() else {
        return;
    };
    let mac = MacAddress::new(mac_str);

    let sys = data.sys_stats.as_ref();
    let cpu = sys.and_then(|s| s.cpu.as_ref()).and_then(NumOrStr::as_f64);
    #[allow(clippy::as_conversions, clippy::cast_precision_loss)]
    let mem_pct = match (
        sys.and_then(|s| s.mem_used.as_ref())
            .and_then(NumOrStr::as_i64),
        sys.and_then(|s| s.mem_total.as_ref())
            .and_then(NumOrStr::as_i64),
    ) {
        (Some(used), Some(total)) if total > 0 => Some((used as f64 / total as f64) * 100.0),
        _ => None,
    };
    let load_averages: [Option<f64>; 3] = [
        sys.and_then(|s| s.loadavg_1.as_ref())
            .and_then(NumOrStr::as_f64),
        sys.and_then(|s| s.loadavg_5.as_ref())
            .and_then(NumOrStr::as_f64),
        sys.and_then(|s| s.loadavg_15.as_ref())
            .and_then(NumOrStr::as_f64),
    ];

    let uplink = data.uplink.as_ref();
    let rate = |value: Option<&NumOrStr>| value.and_then(NumOrStr::as_f64).and_then(whole_rate);
    let tx =
        rate(uplink.and_then(|u| u.tx_bytes_r.as_ref())).or_else(|| rate(data.tx_bytes_r.as_ref()));
    let rx =
        rate(uplink.and_then(|u| u.rx_bytes_r.as_ref())).or_else(|| rate(data.rx_bytes_r.as_ref()));
    let bandwidth = tx.zip(rx).map(|(tx, rx)| Bandwidth {
        tx_bytes_per_sec: tx,
        rx_bytes_per_sec: rx,
    });

    let uptime: Option<u64> = data
        .underscore_uptime
        .as_ref()
        .or(data.uptime.as_ref())
        .and_then(NumOrStr::as_i64)
        .and_then(|value| value.try_into().ok());
    let client_count = data
        .num_sta
        .as_ref()
        .and_then(NumOrStr::as_u64)
        .map(|num_sta| u32::try_from(num_sta).unwrap_or(u32::MAX));
    let wan_ipv6 = parse_wan_ipv6(data.wan1.as_ref().and_then(|wan| wan.ipv6.as_ref()));
    // A frame that leaves the addresses out says nothing about them.
    let ipv6_addresses = data.ipv6.as_ref().map(|ipv6| parse_ipv6_list(Some(ipv6)));

    // Merge under the key's lock: a full refresh replacing or removing this
    // device on another worker must not be undone by a stale copy.
    store.devices.update_existing(mac.as_str(), |existing| {
        let mut device = existing.clone();
        // A frame without a rate leaves the last one standing, with the
        // time it was measured to show its age.
        if bandwidth.is_some() {
            device.stats.uplink_bandwidth = bandwidth;
            device.stats.uplink_measured_at = Some(Timestamp::now());
        }
        if let Some(cpu) = cpu {
            device.stats.cpu_utilization_pct = Some(cpu);
        }
        if let Some(mem_pct) = mem_pct {
            device.stats.memory_utilization_pct = Some(mem_pct);
        }
        if let Some(load) = load_averages[0] {
            device.stats.load_average_1m = Some(load);
        }
        if let Some(load) = load_averages[1] {
            device.stats.load_average_5m = Some(load);
        }
        if let Some(load) = load_averages[2] {
            device.stats.load_average_15m = Some(load);
        }
        if uptime.is_some() {
            device.stats.uptime_secs = uptime;
        }
        if client_count.is_some() {
            device.client_count = client_count;
        }
        if wan_ipv6.is_some() {
            device.wan_ipv6.clone_from(&wan_ipv6);
        }
        if let Some(addresses) = &ipv6_addresses {
            device.ipv6_addresses.clone_from(addresses);
        }
        device
    });
}

/// Process commands from the mpsc channel, routing each to the
/// appropriate Session API call.
///
/// `cancel` is the token of the connection this processor serves. On
/// cancellation the receiver is dropped along with any queued commands,
/// whose callers then see the controller as disconnected.
pub(super) async fn command_processor_task(
    controller: Controller,
    mut rx: mpsc::Receiver<CommandEnvelope>,
    cancel: CancellationToken,
) {
    loop {
        tokio::select! {
            biased;
            () = cancel.cancelled() => break,
            envelope = rx.recv() => {
                let Some(envelope) = envelope else { break };
                let result = super::commands::route_command(&controller, envelope.command).await;
                let _ = envelope.response_tx.send(result);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::model::{Device, EntityId};
    use crate::session::models::SessionDevice;

    const GATEWAY: &str = "aa:bb:cc:00:00:01";

    fn sync(store: &DataStore, frame: &Value) -> Device {
        let mut data = json!({ "mac": GATEWAY });
        for (key, value) in frame.as_object().expect("frame") {
            data[key] = value.clone();
        }
        apply_device_sync(store, &serde_json::from_value(data).expect("device sync"));
        let device = store.device_by_mac(&MacAddress::new(GATEWAY));
        Device::clone(&device.expect("the gateway"))
    }

    #[test]
    fn a_gateway_gone_quiet_reads_zero_and_a_missing_rate_keeps_its_age() {
        let store = DataStore::new();
        let gateway: SessionDevice =
            serde_json::from_value(json!({ "_id": "gw", "mac": GATEWAY, "type": "udm" }))
                .expect("session device");
        let (key, id) = (GATEWAY.to_owned(), EntityId::from("gw"));
        store.devices.upsert(key, id, gateway.into());
        let rate = |device: &Device| {
            let rate = device.stats.uplink_bandwidth;
            rate.map(|rate| (rate.tx_bytes_per_sec, rate.rx_bytes_per_sec))
        };

        let busy = sync(
            &store,
            &json!({ "uplink": { "tx_bytes-r": 900.4, "rx_bytes-r": 7_000 } }),
        );
        assert_eq!(rate(&busy), Some((900, 7_000)));
        let measured = busy.stats.uplink_measured_at;
        assert!(measured.is_some());

        // The frame is news of the gateway, but not of its rate.
        let silent = sync(&store, &json!({ "uptime": 60 }));
        assert_eq!(silent.stats.uptime_secs, Some(60));
        assert_eq!(rate(&silent), Some((900, 7_000)));
        assert_eq!(silent.stats.uplink_measured_at, measured);

        let idle = sync(&store, &json!({ "tx_bytes-r": 0, "rx_bytes-r": 0 }));
        assert_eq!(rate(&idle), Some((0, 0)));
        assert!(idle.stats.uplink_measured_at > measured);
    }
}
