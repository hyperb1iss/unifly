//! Data bridge — connects [Controller] streams to TUI actions.
//!
//! Runs as a background task: subscribes to entity streams and connection
//! state from the controller, forwarding every change as an [`Action`]
//! through the TUI's action channel, marked with the controller it is from.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use unifly_api::{Client, ConnectionState, Controller, Event, HealthSummary};

use crate::sanitizer::Sanitizer;
use crate::tui::action::Action;

/// The way back for work that reads or drives one controller, handed to
/// the task that does it. It marks what it sends with the controller the
/// session had at the time, so what is still on its way when the session
/// moves to another one is dropped instead of being taken for its data.
#[derive(Clone)]
pub struct Deliveries {
    pub(super) generation: u64,
    pub(super) action_tx: mpsc::UnboundedSender<Action>,
}

impl Deliveries {
    pub fn send(&self, action: Action) {
        let _ = self.action_tx.send(Action::FromController {
            generation: self.generation,
            action: Box::new(action),
        });
    }
}

/// Delay before connect attempt `attempt + 1`: exponential from 2s,
/// doubling each attempt, capped at 30s.
fn connect_backoff(attempt: u32) -> Duration {
    const BASE_SECS: u64 = 2;
    const MAX_SECS: u64 = 30;
    let exponent = attempt.saturating_sub(1).min(6);
    Duration::from_secs((BASE_SECS << exponent).min(MAX_SECS))
}

/// The action reporting a connection state the controller publishes once
/// the bridge is connected. A dropped connection and a failed reconnect
/// both leave it down, so they read as disconnected, which offers a manual
/// retry, each with its cause. The bridge reports its own connect attempts,
/// so the controller's `Connecting` adds nothing.
fn connection_action(state: &ConnectionState) -> Option<Action> {
    match state {
        ConnectionState::Connected => Some(Action::Connected),
        ConnectionState::Disconnected => Some(Action::Disconnected("lost the connection".into())),
        ConnectionState::Reconnecting { attempt } => {
            Some(Action::Reconnecting { attempt: *attempt })
        }
        ConnectionState::Failed => Some(Action::Disconnected("could not reconnect".into())),
        ConnectionState::Connecting => None,
    }
}

/// Pass on `health`, if any, then whether the last read of it failed. A
/// report clears the failure on screen, and the two come over channels of
/// their own, so the flag is read again after every report.
fn send_health(
    deliveries: &Deliveries,
    health: Option<Arc<Vec<HealthSummary>>>,
    failed: &mut watch::Receiver<bool>,
    sanitizer: Option<&Sanitizer>,
) {
    if let Some(health) = health {
        let health = match sanitizer {
            Some(sanitizer) => sanitizer.sanitize_health_vec(&health),
            None => health,
        };
        deliveries.send(Action::HealthUpdated(health));
    }
    if *failed.borrow_and_update() {
        deliveries.send(Action::HealthFailed);
    }
}

/// Spawn the data bridge connecting [`Controller`] reactive streams to the TUI.
///
/// Connects to the controller (retrying failed attempts with bounded
/// exponential backoff), sends initial data snapshots, then loops
/// forwarding every entity change and connection-state transition as an
/// [`Action`]. Shuts down cleanly on cancellation.
///
/// When `sanitizer` is `Some`, all entity payloads are sanitized before
/// being sent to the TUI, replacing PII with deterministic fakes.
#[allow(clippy::cognitive_complexity, clippy::too_many_lines)]
pub async fn spawn_data_bridge(
    controller: Controller,
    deliveries: Deliveries,
    cancel: CancellationToken,
    sanitizer: Option<Arc<Sanitizer>>,
) {
    let mut attempt: u32 = 1;
    loop {
        if cancel.is_cancelled() {
            debug!("data bridge cancelled before connect attempt");
            return;
        }

        // The first attempt is the connect itself; only later ones retry.
        let status = if attempt == 1 {
            Action::Connecting
        } else {
            Action::Reconnecting { attempt }
        };
        deliveries.send(status);

        let connect_result = tokio::select! {
            biased;
            () = cancel.cancelled() => {
                // The dropped connect may have installed clients or even
                // spawned background tasks under the controller's current
                // child token; disconnect reaps them so a successor bridge
                // starts from a clean controller.
                debug!("data bridge cancelled mid-connect; cleaning up");
                controller.disconnect().await;
                return;
            }
            result = controller.connect() => result,
        };

        match connect_result {
            Ok(()) => break,
            Err(e) => {
                warn!(error = %e, attempt, "failed to connect to controller");
                deliveries.send(Action::Disconnected(format!("{e}")));

                tokio::select! {
                    () = cancel.cancelled() => {
                        debug!("data bridge cancelled while waiting to reconnect");
                        return;
                    }
                    () = tokio::time::sleep(connect_backoff(attempt)) => {}
                }

                attempt = attempt.saturating_add(1);
            }
        }
    }

    deliveries.send(Action::Connected);
    // The demo fleet answers every read from its simulation, whatever
    // clients it holds.
    let demo = controller.is_demo();
    deliveries.send(Action::AccessUpdated(crate::tui::action::Access {
        integration: demo || controller.has_integration_access().await,
        session: demo || controller.has_session_access().await,
        live_events: demo || controller.has_live_event_access().await,
    }));
    // Surface any warnings from connect (e.g. Session auth failure)
    for warning in controller.take_warnings().await {
        deliveries.send(Action::Notify(
            crate::tui::action::Notification::warning("").because(warning),
        ));
    }

    // Subscribe to entity streams
    let mut devices = controller.devices();
    let mut clients = controller.clients();
    let mut networks = controller.networks();
    let mut fw_policies = controller.firewall_policies();
    let mut fw_zones = controller.firewall_zones();
    let mut acl_rules = controller.acl_rules();
    let mut nat_policies = controller.nat_policies();
    let mut dns_policies = controller.dns_policies();
    let mut vouchers = controller.vouchers();
    let mut wifi = controller.wifi_broadcasts();
    let mut events = controller.events();
    let mut conn_state = controller.connection_state();
    let mut site_health = controller.site_health();
    let mut health_failed = controller.site_health_failed();

    // Push initial snapshots so screens have data immediately.
    // When demo mode is active, every payload passes through the sanitizer.
    macro_rules! san_vec {
        ($snap:expr, $method:ident) => {
            match &sanitizer {
                Some(s) => s.$method(&$snap),
                None => $snap.clone(),
            }
        };
    }

    // A network or an access point is often named after an SSID, a port after
    // the client on it, and text can hold either. All of them reach the
    // screens before the WiFi list does.
    let learn = |clients: &[Arc<Client>]| {
        sanitizer
            .as_ref()
            .is_some_and(|s| s.learn(&controller.wifi_broadcasts_snapshot(), clients))
    };
    learn(clients.current());

    macro_rules! send_lists {
        () => {
            deliveries.send(Action::DevicesUpdated(san_vec!(
                devices.current(),
                sanitize_devices
            )));
            deliveries.send(Action::ClientsUpdated(san_vec!(
                clients.current(),
                sanitize_clients
            )));
            deliveries.send(Action::NetworksUpdated(san_vec!(
                networks.current(),
                sanitize_networks
            )));
            deliveries.send(Action::FirewallPoliciesUpdated(san_vec!(
                fw_policies.current(),
                sanitize_firewall_policies
            )));
            deliveries.send(Action::FirewallZonesUpdated(san_vec!(
                fw_zones.current(),
                sanitize_firewall_zones
            )));
            deliveries.send(Action::AclRulesUpdated(san_vec!(
                acl_rules.current(),
                sanitize_acl_rules
            )));
            deliveries.send(Action::NatPoliciesUpdated(san_vec!(
                nat_policies.current(),
                sanitize_nat_policies
            )));
            deliveries.send(Action::DnsPoliciesUpdated(san_vec!(
                dns_policies.current(),
                sanitize_dns_policies
            )));
            deliveries.send(Action::VouchersUpdated(san_vec!(
                vouchers.current(),
                sanitize_vouchers
            )));
            deliveries.send(Action::WifiBroadcastsUpdated(san_vec!(
                wifi.current(),
                sanitize_wifi_broadcasts
            )));
        };
    }
    send_lists!();

    // Push initial events from the DataStore snapshot (the broadcast channel
    // fires during connect(), before we subscribe, so those are lost).
    // The store is unordered; screens append in arrival order, so replay
    // the backlog oldest first.
    let mut events_snap: Vec<Arc<Event>> = controller.events_snapshot().to_vec();
    events_snap.sort_by_key(|event| event.timestamp);
    let events_snap = match &sanitizer {
        Some(s) => s.sanitize_events_vec(&events_snap),
        None => events_snap,
    };
    for evt in events_snap {
        deliveries.send(Action::EventReceived(evt));
    }

    // Push initial health snapshot. An empty one has not been read yet.
    let health = site_health.borrow_and_update().clone();
    let health = (!health.is_empty()).then_some(health);
    send_health(
        &deliveries,
        health,
        &mut health_failed,
        sanitizer.as_deref(),
    );

    // Stream loop — forward every change until cancelled
    loop {
        tokio::select! {
            biased;

            () = cancel.cancelled() => break,

            Some(d) = devices.changed() => {
                let d = san_vec!(d, sanitize_devices);
                deliveries.send(Action::DevicesUpdated(d));
            }
            Some(c) = clients.changed() => {
                if learn(&c) {
                    send_lists!();
                } else {
                    let c = san_vec!(c, sanitize_clients);
                    deliveries.send(Action::ClientsUpdated(c));
                }
            }
            Some(n) = networks.changed() => {
                let n = san_vec!(n, sanitize_networks);
                deliveries.send(Action::NetworksUpdated(n));
            }
            Some(p) = fw_policies.changed() => {
                let p = san_vec!(p, sanitize_firewall_policies);
                deliveries.send(Action::FirewallPoliciesUpdated(p));
            }
            Some(z) = fw_zones.changed() => {
                let z = san_vec!(z, sanitize_firewall_zones);
                deliveries.send(Action::FirewallZonesUpdated(z));
            }
            Some(a) = acl_rules.changed() => {
                let a = san_vec!(a, sanitize_acl_rules);
                deliveries.send(Action::AclRulesUpdated(a));
            }
            Some(n) = nat_policies.changed() => {
                let n = san_vec!(n, sanitize_nat_policies);
                deliveries.send(Action::NatPoliciesUpdated(n));
            }
            Some(d) = dns_policies.changed() => {
                let d = san_vec!(d, sanitize_dns_policies);
                deliveries.send(Action::DnsPoliciesUpdated(d));
            }
            Some(v) = vouchers.changed() => {
                let v = san_vec!(v, sanitize_vouchers);
                deliveries.send(Action::VouchersUpdated(v));
            }
            Some(w) = wifi.changed() => {
                if learn(&[]) {
                    send_lists!();
                } else {
                    let w = san_vec!(w, sanitize_wifi_broadcasts);
                    deliveries.send(Action::WifiBroadcastsUpdated(w));
                }
            }
            Ok(event) = events.recv() => {
                let event = match &sanitizer {
                    Some(s) => Arc::new(s.sanitize_event(&event)),
                    None => event,
                };
                deliveries.send(Action::EventReceived(event));
            }
            Ok(()) = site_health.changed() => {
                let health = Some(site_health.borrow_and_update().clone());
                send_health(&deliveries, health, &mut health_failed, sanitizer.as_deref());
            }
            Ok(()) = health_failed.changed() => {
                send_health(&deliveries, None, &mut health_failed, None);
            }
            Ok(()) = conn_state.changed() => {
                let state = conn_state.borrow_and_update().clone();
                if let Some(action) = connection_action(&state) {
                    deliveries.send(action);
                }
            }
        }
    }

    controller.disconnect().await;
    debug!("data bridge shut down");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deliveries() -> (Deliveries, mpsc::UnboundedReceiver<Action>) {
        let (action_tx, rx) = mpsc::unbounded_channel();
        let generation = 0;
        (
            Deliveries {
                generation,
                action_tx,
            },
            rx,
        )
    }

    #[test]
    fn connect_backoff_doubles_from_two_seconds() {
        assert_eq!(connect_backoff(1), Duration::from_secs(2));
        assert_eq!(connect_backoff(2), Duration::from_secs(4));
        assert_eq!(connect_backoff(3), Duration::from_secs(8));
        assert_eq!(connect_backoff(4), Duration::from_secs(16));
    }

    #[test]
    fn connect_backoff_caps_at_thirty_seconds() {
        assert_eq!(connect_backoff(5), Duration::from_secs(30));
        assert_eq!(connect_backoff(6), Duration::from_secs(30));
        assert_eq!(connect_backoff(u32::MAX), Duration::from_secs(30));
    }

    #[test]
    fn a_dropped_or_failed_connection_reads_as_disconnected_with_its_cause() {
        for (state, cause) in [
            (ConnectionState::Disconnected, "lost the connection"),
            (ConnectionState::Failed, "could not reconnect"),
        ] {
            let action = connection_action(&state);
            assert!(
                matches!(action, Some(Action::Disconnected(ref reason)) if reason == cause),
                "{state:?}: {action:?}"
            );
        }
        assert!(matches!(
            connection_action(&ConnectionState::Reconnecting { attempt: 3 }),
            Some(Action::Reconnecting { attempt: 3 })
        ));
        assert!(matches!(
            connection_action(&ConnectionState::Connected),
            Some(Action::Connected)
        ));
        // The bridge reports its own connect attempts.
        assert!(connection_action(&ConnectionState::Connecting).is_none());
    }

    /// A read that failed right after one that worked can be seen first.
    /// The report that follows is the older of the two and must not leave
    /// the screens saying all clear.
    #[test]
    fn an_older_health_report_never_clears_a_newer_failure() {
        let (deliveries, mut rx) = deliveries();
        let mut last = || {
            let sent = std::iter::from_fn(|| rx.try_recv().ok());
            sent.last().map(|action| action.inner().clone())
        };
        let (failed, mut reads_failed) = watch::channel(false);
        let report = || Some(Arc::new(Vec::new()));

        failed.send_replace(true);
        send_health(&deliveries, None, &mut reads_failed, None);
        assert!(matches!(last(), Some(Action::HealthFailed)));
        send_health(&deliveries, report(), &mut reads_failed, None);
        assert!(matches!(last(), Some(Action::HealthFailed)));

        failed.send_replace(false);
        send_health(&deliveries, None, &mut reads_failed, None);
        assert!(last().is_none());
        send_health(&deliveries, report(), &mut reads_failed, None);
        assert!(matches!(last(), Some(Action::HealthUpdated(_))));
    }

    #[tokio::test]
    async fn the_first_attempt_reports_connecting() {
        let controller = Controller::demo(unifly_api::DemoFleetOptions::default());
        let (deliveries, mut rx) = deliveries();
        let cancel = CancellationToken::new();
        let bridge = tokio::spawn(Box::pin(spawn_data_bridge(
            controller,
            deliveries,
            cancel.clone(),
            None,
        )));

        let first = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("the bridge reports its first attempt")
            .expect("the bridge is still running");
        assert!(matches!(first.inner(), Action::Connecting), "{first:?}");

        cancel.cancel();
        bridge.await.expect("bridge task");
    }

    /// A voucher's code is a way onto the network. A redacting session gets
    /// neither the ones there at the start nor one made later.
    #[tokio::test]
    async fn a_redacting_session_never_receives_a_voucher_code() {
        let controller = Controller::demo(unifly_api::DemoFleetOptions::default());
        let sanitizer = Arc::new(Sanitizer::new(&crate::config::DemoConfig::default()));
        let (deliveries, mut rx) = deliveries();
        let cancel = CancellationToken::new();
        let bridge = tokio::spawn(Box::pin(spawn_data_bridge(
            controller.clone(),
            deliveries,
            cancel.clone(),
            Some(sanitizer),
        )));
        let mut listed = async |count: usize| loop {
            let action = tokio::time::timeout(Duration::from_secs(10), rx.recv())
                .await
                .expect("the vouchers arrive")
                .expect("the bridge is still running");
            if let Action::VouchersUpdated(vouchers) = action.inner()
                && vouchers.len() == count
            {
                return Arc::clone(vouchers);
            }
        };

        let first = listed(12).await;
        let made = unifly_api::Command::CreateVouchers(unifly_api::CreateVouchersRequest {
            count: 1,
            name: None,
            time_limit_minutes: Some(60),
            data_usage_limit_mb: None,
            rx_rate_limit_kbps: None,
            tx_rate_limit_kbps: None,
            authorized_guest_limit: None,
        });
        controller.execute(made).await.expect("create");
        controller.refresh_vouchers().await.expect("refresh");
        let later = listed(13).await;

        let real = controller.vouchers_snapshot();
        assert_eq!(real.len(), 13);
        for shown in first.iter().chain(later.iter()) {
            assert!(real.iter().all(|held| held.code != shown.code));
        }

        cancel.cancel();
        bridge.await.expect("bridge task");
    }

    /// Devices reach the screens before the SSIDs some are named after. A
    /// name on screen that turns into an SSID later changes there, also in a
    /// list with nothing else new, as the zones are.
    #[tokio::test]
    async fn a_record_named_like_an_ssid_never_shows_it() {
        let controller = Controller::demo(unifly_api::DemoFleetOptions::default());
        controller.connect().await.expect("demo");
        let rename_ssid = async |name: &str| {
            let rename = unifly_api::Command::UpdateWifiBroadcast {
                id: controller.wifi_broadcasts_snapshot()[0].id.clone(),
                update: unifly_api::UpdateWifiBroadcastRequest {
                    name: Some(name.to_owned()),
                    ..Default::default()
                },
            };
            controller.execute(rename).await.expect("rename");
            controller.full_refresh().await.expect("refresh");
        };
        let device = controller.devices_snapshot()[0].name.clone();
        let device = device.expect("a named device");
        let zone = controller.firewall_zones_snapshot()[0].name.clone();
        rename_ssid(&device).await;

        let (deliveries, mut rx) = deliveries();
        let cancel = CancellationToken::new();
        let bridge = tokio::spawn(Box::pin(spawn_data_bridge(
            controller.clone(),
            deliveries,
            cancel.clone(),
            Some(Arc::new(Sanitizer::new(
                &crate::config::DemoConfig::default(),
            ))),
        )));
        let mut zone_shows = async |shown: bool| loop {
            let action = rx.recv().await.expect("the bridge is still running");
            match action.inner() {
                Action::DevicesUpdated(devices) => assert!(
                    devices
                        .iter()
                        .all(|held| held.name.as_ref() != Some(&device))
                ),
                Action::FirewallZonesUpdated(zones)
                    if zones.iter().any(|held| held.name == zone) == shown =>
                {
                    break;
                }
                _ => {}
            }
        };
        // The demo never stops sending, so the deadline is for all of it.
        tokio::time::timeout(Duration::from_secs(10), async {
            zone_shows(true).await;
            rename_ssid(&zone).await;
            zone_shows(false).await;
        })
        .await
        .expect("the zones are sent again under their new name");

        cancel.cancel();
        bridge.await.expect("bridge task");
    }

    /// The WiFi list goes out last, and no client names this SSID earlier.
    #[tokio::test]
    async fn text_never_shows_an_ssid_nobody_is_on() {
        const SSID: &str = "neonharbor";
        let controller = Controller::demo(unifly_api::DemoFleetOptions::default());
        controller.connect().await.expect("demo");
        let rename = unifly_api::Command::UpdateWifiBroadcast {
            id: controller.wifi_broadcasts_snapshot()[0].id.clone(),
            update: unifly_api::UpdateWifiBroadcastRequest {
                name: Some(SSID.to_owned()),
                ..Default::default()
            },
        };
        controller.execute(rename).await.expect("rename");
        controller.full_refresh().await.expect("refresh");
        let on_it = || {
            let mut clients = controller.clients_snapshot().to_vec();
            clients.retain(|client| {
                let wireless = client.wireless.as_ref();
                wireless.and_then(|w| w.ssid.as_deref()) == Some(SSID)
            });
            clients
        };
        for client in on_it() {
            let mac = client.mac.clone();
            let block = unifly_api::Command::BlockClient { mac };
            controller.execute(block).await.expect("block");
        }
        controller.full_refresh().await.expect("refresh");
        assert!(on_it().is_empty());
        let shows_it = |records: &[Arc<unifly_api::model::DnsPolicy>]| {
            records.iter().any(|record| record.domain.contains(SSID))
        };
        assert!(shows_it(&controller.dns_policies_snapshot()));

        let (deliveries, mut rx) = deliveries();
        let cancel = CancellationToken::new();
        let bridge = tokio::spawn(Box::pin(spawn_data_bridge(
            controller.clone(),
            deliveries,
            cancel.clone(),
            Some(Arc::new(Sanitizer::new(
                &crate::config::DemoConfig::default(),
            ))),
        )));
        let records = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let action = rx.recv().await.expect("the bridge is still running");
                if let Action::DnsPoliciesUpdated(records) = action.inner() {
                    break records.clone();
                }
            }
        })
        .await
        .expect("the DNS records are sent");
        assert!(!records.is_empty() && !shows_it(&records), "{records:?}");

        cancel.cancel();
        bridge.await.expect("bridge task");
    }

    #[tokio::test]
    async fn bridge_exits_before_connecting_when_already_cancelled() {
        // Loopback port 1 so a regression fails on a refused local connect
        // instead of reaching a plausible real controller address. The
        // passing path performs no I/O at all: the guard returns first.
        let config = unifly_api::ControllerConfig {
            url: "https://127.0.0.1:1"
                .parse()
                .expect("loopback URL is valid"),
            websocket_enabled: false,
            refresh_interval_secs: 0,
            ..unifly_api::ControllerConfig::default()
        };
        let controller = Controller::new(config);
        let (deliveries, mut rx) = deliveries();
        let cancel = CancellationToken::new();
        cancel.cancel();

        // Boxed: the bridge future is just over clippy's large_futures
        // threshold, and this is a test stack, not a hot path.
        Box::pin(tokio::time::timeout(
            Duration::from_secs(10),
            spawn_data_bridge(controller, deliveries, cancel, None),
        ))
        .await
        .expect("cancelled bridge should exit immediately");

        assert!(
            rx.try_recv().is_err(),
            "cancelled bridge must not emit actions or attempt a connect"
        );
    }
}
