use std::collections::HashSet;

use crate::command::Command;
use crate::demo::DEFAULT_DEMO_SEED;
use crate::demo::fleet::Fleet;
use crate::demo::fleet::vpn::SECRET;
use crate::demo::sim::Simulation;
use crate::demo::tests::anchor as now;
use crate::model::{ClientType, VpnInventory};

fn sim() -> Simulation {
    Simulation::new(Fleet::generate(DEFAULT_DEMO_SEED, now()))
}

fn status(inventory: &VpnInventory, name: &str) -> Option<String> {
    let profile = inventory.clients.iter().find(|c| c.name == name)?;
    let connections = inventory.connections.as_ref()?;
    let connection = connections.iter().find(|c| c.id == profile.id)?;
    connection.status.clone()
}

#[test]
fn every_kind_of_vpn_is_on_show_and_no_secret_is() {
    let sim = sim();
    let vpn = sim.vpn_inventory();
    assert_eq!(
        (vpn.servers.len(), vpn.site_to_site.len(), vpn.clients.len()),
        (2, 1, 2)
    );
    assert!(vpn.servers.iter().any(|server| !server.enabled));
    for client in &vpn.clients {
        assert!(client.server_address.is_some() && client.server_port.is_some());
    }

    // The tunnel's association is matched by its far end.
    let sas = vpn.ipsec_sas.as_ref().expect("associations");
    assert_eq!(sas[0].remote_ip, vpn.site_to_site[0].remote_host);

    let raw = format!("{:?}", sim.fleet.vpn);
    assert!(raw.contains(SECRET), "the records carry keys to mask");
    let shown = serde_json::to_string(&vpn).expect("serializes");
    assert!(!shown.contains(SECRET), "{shown}");
}

/// The dashboard's count, the client list, and the peers are three views
/// of the same remote users.
#[test]
fn connected_remote_users_are_clients_and_count_in_site_health() {
    let sim = sim();
    let connected: HashSet<String> = sim
        .fleet
        .clients
        .iter()
        .map(|demo| &demo.client)
        .filter(|client| client.client_type == ClientType::Vpn)
        .filter_map(|client| client.ip.map(|ip| ip.to_string()))
        .collect();
    let peers = sim.vpn_inventory().peers.expect("peers");
    let on = peers
        .iter()
        .filter_map(|peer| peer.interface_ip.as_ref())
        .filter(|ip| connected.contains(*ip))
        .count();
    assert_eq!((on, connected.len()), (2, 2));
    assert_eq!(sim.vpn_health()["remote_user_num_active"], 2);
}

#[test]
fn a_restarted_connection_dials_and_comes_up() {
    let mut sim = sim();
    let vpn = sim.vpn_inventory();
    let truck = "Location truck";
    assert_eq!(status(&vpn, truck).as_deref(), Some("DISCONNECTED"));
    let id = vpn
        .clients
        .iter()
        .find(|client| client.name == truck)
        .expect("the connection")
        .id
        .clone();

    sim.apply_command(Command::RestartVpnClientConnection { id }, now())
        .expect("it restarts");
    assert_eq!(
        status(&sim.vpn_inventory(), truck).as_deref(),
        Some("CONNECTING")
    );
    let events: Vec<String> = (0..super::DIAL_TICKS)
        .flat_map(|_| sim.step(now()).events)
        .map(|event| event.message)
        .collect();
    assert_eq!(
        status(&sim.vpn_inventory(), truck).as_deref(),
        Some("CONNECTED")
    );
    assert!(events.contains(&"VPN client Location truck connected".to_owned()));
}
