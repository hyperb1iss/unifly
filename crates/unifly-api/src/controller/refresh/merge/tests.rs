use crate::integration_types::{ClientResponse, DeviceResponse};
use crate::model::{Client, Device};
use crate::session::models::SessionClientEntry;

#[test]
fn hybrid_clients_take_the_session_network_name() {
    let mut clients: Vec<Client> = vec![
        ClientResponse {
            id: uuid::Uuid::from_u128(1),
            name: "render-07".into(),
            client_type: "WIRED".into(),
            ip_address: Some("10.40.20.17".into()),
            connected_at: None,
            uplink_device_id: None,
            mac_address: Some("3e:bf:ec:41:e9:0c".into()),
            access: serde_json::json!({ "type": "DEFAULT" }),
        }
        .into(),
    ];
    let session: SessionClientEntry = serde_json::from_value(serde_json::json!({
        "_id": "abc",
        "mac": "3e:bf:ec:41:e9:0c",
        "ip": "10.40.20.17",
        "network": "Render",
        "network_id": "5f1a2b3c4d5e6f7a8b9c0d1e"
    }))
    .expect("deserialize");

    super::merge_session_clients(&mut clients, &[], &[session], &[]);

    assert_eq!(clients[0].network_name.as_deref(), Some("Render"));
}

#[test]
fn hybrid_clients_take_the_session_ipv6_addresses() {
    let mut clients: Vec<Client> = vec![
        ClientResponse {
            id: uuid::Uuid::from_u128(1),
            name: "selene".into(),
            client_type: "WIRELESS".into(),
            ip_address: Some("10.4.20.198".into()),
            connected_at: None,
            uplink_device_id: None,
            mac_address: Some("3e:bf:ec:41:e9:0d".into()),
            access: serde_json::json!({ "type": "DEFAULT" }),
        }
        .into(),
    ];
    let session: SessionClientEntry = serde_json::from_value(serde_json::json!({
        "_id": "abc",
        "mac": "3e:bf:ec:41:e9:0d",
        "ip": "10.4.20.198",
        "last_ipv6": ["2001:db8:3fa::9"],
    }))
    .expect("deserialize");

    super::merge_session_clients(&mut clients, &[], &[session], &[]);

    assert!(clients[0].has_address("2001:db8:3fa::9".parse().expect("address")));
}

/// The MAC ties the records together, so a client with no IPv4 address
/// still takes its session addresses.
#[test]
fn an_ipv6_only_client_is_merged_by_its_mac() {
    let mut clients: Vec<Client> = vec![
        ClientResponse {
            id: uuid::Uuid::from_u128(2),
            name: "printer".into(),
            client_type: "WIRED".into(),
            ip_address: None,
            connected_at: None,
            uplink_device_id: None,
            mac_address: Some("3E:BF:EC:41:E9:0E".into()),
            access: serde_json::json!({ "type": "DEFAULT" }),
        }
        .into(),
    ];
    let session: SessionClientEntry = serde_json::from_value(serde_json::json!({
        "_id": "abc",
        "mac": "3e:bf:ec:41:e9:0e",
        "hostname": "printer-lab",
        "ipv6_addresses": ["2001:db8:3fa::7"],
    }))
    .expect("deserialize");

    super::merge_session_clients(&mut clients, &[], &[session], &[]);

    assert_eq!(clients[0].hostname.as_deref(), Some("printer-lab"));
    assert_eq!(clients[0].primary_address(), "2001:db8:3fa::7".parse().ok());
}

/// A record without a MAC falls back to its address, but not to one two
/// stations report.
#[test]
fn an_address_two_stations_share_merges_neither() {
    let mut clients: Vec<Client> = vec![
        ClientResponse {
            id: uuid::Uuid::from_u128(3),
            name: "vpn-peer".into(),
            client_type: "VPN".into(),
            ip_address: Some("10.4.30.5".into()),
            connected_at: None,
            uplink_device_id: None,
            mac_address: None,
            access: serde_json::json!({ "type": "DEFAULT" }),
        }
        .into(),
    ];
    let station = |mac: &str, hostname: &str| -> SessionClientEntry {
        serde_json::from_value(serde_json::json!({
            "_id": mac, "mac": mac, "ip": "10.4.30.5", "hostname": hostname,
            "ipv6_addresses": ["2001:db8:30::5"],
        }))
        .expect("deserialize")
    };
    let sessions = [
        station("3e:bf:ec:41:e9:01", "one"),
        station("3e:bf:ec:41:e9:02", "two"),
    ];

    let user = serde_json::from_value(serde_json::json!({
        "_id":"one","mac":"3e:bf:ec:41:e9:01","use_fixedip":true,"fixed_ip":"10.4.30.5"
    }))
    .expect("user");
    super::merge_session_clients(&mut clients, &[], &sessions, &[user]);
    assert!(!clients[0].use_fixedip);
    assert_eq!(clients[0].fixed_ip, None);

    assert_eq!(clients[0].hostname, None);
    assert_eq!(clients[0].ipv6_addresses, Vec::<std::net::Ipv6Addr>::new());
}

#[test]
fn a_reused_ip_never_overrides_a_valid_client_mac() {
    let mut integration: Client = ClientResponse {
        id: uuid::Uuid::from_u128(4),
        name: "studio".into(),
        client_type: "WIRELESS".into(),
        ip_address: Some("10.4.30.5".into()),
        connected_at: None,
        uplink_device_id: Some(uuid::Uuid::from_u128(5)),
        mac_address: Some("3e:bf:ec:41:e9:01".into()),
        access: serde_json::json!({}),
    }
    .into();
    let user = serde_json::from_value(serde_json::json!({
        "_id":"b","mac":"3e:bf:ec:41:e9:02","use_fixedip":true,"fixed_ip":"10.4.30.5"
    }))
    .expect("user");
    for wired in [false, true] {
        let station = serde_json::from_value(serde_json::json!({
            "_id":"b","mac":"3e:bf:ec:41:e9:02","ip":"10.4.30.5","hostname":"wrong-machine",
            "ap_mac":"3e:bf:ec:41:e9:03","sw_mac":"3e:bf:ec:41:e9:04",
            "is_wired":wired,"sw_port":5,"signal":-62,"tx_bytes":321
        }))
        .expect("station");
        let mut clients = [integration.clone()];
        super::merge_session_clients(
            &mut clients,
            &[],
            std::slice::from_ref(&station),
            std::slice::from_ref(&user),
        );
        let client = &clients[0];
        assert_eq!(client.hostname, None);
        assert_eq!(client.tx_bytes, None);
        assert_eq!(client.uplink_device_mac, None);
        assert_eq!(client.switch_port, None);
        assert!(client.wireless.is_none());
        assert_eq!(client.fixed_ip, None);
        assert!(!client.use_fixedip);

        // A record without a MAC may still use the unique station at this address.
        let mut missing = integration.clone();
        missing.mac = crate::model::MacAddress::new(missing.id.to_string());
        super::merge_session_clients(
            std::slice::from_mut(&mut missing),
            &[],
            &[station],
            std::slice::from_ref(&user),
        );
        assert_eq!(missing.hostname.as_deref(), Some("wrong-machine"));
        assert!(missing.use_fixedip);
        assert_eq!(
            missing.fixed_ip,
            Some("10.4.30.5".parse().expect("address"))
        );
        integration.client_type = crate::model::ClientType::Wired;
    }
}

/// The two switches or access points a client moves between.
fn two_devices() -> [Device; 2] {
    [(10, OLD), (11, NEW)].map(|(number, mac)| {
        serde_json::from_value::<DeviceResponse>(serde_json::json!({
            "id": uuid::Uuid::from_u128(number), "macAddress": mac, "name": mac,
            "model": "USW-24", "state": "ONLINE", "supported": true,
            "firmwareUpdatable": false, "features": ["switching"], "interfaces": {},
        }))
        .expect("device")
        .into()
    })
}

const OLD: &str = "3e:bf:ec:41:e9:0a";
const NEW: &str = "3e:bf:ec:41:e9:0b";

/// Integration and Session can disagree about where a client that just
/// moved is plugged in. The link shown is one switch's, never the name of
/// one with a port of the other.
#[test]
fn a_port_is_taken_only_from_the_switch_the_client_is_on() {
    let (old, new) = (OLD, NEW);
    let devices = two_devices();
    let merged = |uplink: Option<u128>| {
        let mut clients: Vec<Client> = vec![
            ClientResponse {
                id: uuid::Uuid::from_u128(1),
                name: "render-07".into(),
                client_type: "WIRED".into(),
                ip_address: None,
                connected_at: None,
                uplink_device_id: uplink.map(uuid::Uuid::from_u128),
                mac_address: Some("3e:bf:ec:41:e9:0c".into()),
                access: serde_json::json!({ "type": "DEFAULT" }),
            }
            .into(),
        ];
        let station: SessionClientEntry = serde_json::from_value(serde_json::json!({
            "_id": "abc", "mac": "3e:bf:ec:41:e9:0c", "is_wired": true,
            "sw_mac": old, "sw_port": 7
        }))
        .expect("station");
        super::merge_session_clients(&mut clients, &devices, &[station], &[]);
        let client = clients.remove(0);
        let uplink = client.uplink_device_mac.map(|mac| mac.to_string());
        (uplink, client.switch_port)
    };

    assert_eq!(merged(Some(10)), (Some(old.into()), Some(7)));
    assert_eq!(merged(Some(11)), (Some(new.into()), None));
    // With no uplink from Integration, or one not in its device list,
    // the station's own is all there is.
    assert_eq!(merged(None), (Some(old.into()), Some(7)));
    assert_eq!(merged(Some(12)), (Some(old.into()), Some(7)));
}

/// The same for a client that roams: what the old access point measured
/// says nothing of the link to the new one.
#[test]
fn radio_readings_are_taken_only_from_the_access_point_the_client_is_on() {
    let devices = two_devices();
    let merged = |kind: &str, uplink: Option<u128>, ap: Option<&str>| {
        let mut clients: Vec<Client> = vec![
            ClientResponse {
                id: uuid::Uuid::from_u128(1),
                name: "tablet".into(),
                client_type: kind.into(),
                ip_address: None,
                connected_at: None,
                uplink_device_id: uplink.map(uuid::Uuid::from_u128),
                mac_address: Some("3e:bf:ec:41:e9:0c".into()),
                access: serde_json::json!({ "type": "DEFAULT" }),
            }
            .into(),
        ];
        let station: SessionClientEntry = serde_json::from_value(serde_json::json!({
            "_id": "abc", "mac": "3e:bf:ec:41:e9:0c", "is_wired": false,
            "ap_mac": ap, "bssid": OLD, "essid": "Studio", "channel": 36, "radio": "na",
            "signal": -52, "noise": -95, "satisfaction": 98, "tx_rate": 1000, "rx_rate": 1000
        }))
        .expect("station");
        super::merge_session_clients(&mut clients, &devices, &[station], &[]);
        let client = clients.remove(0);
        let uplink = client.uplink_device_mac.map(|mac| mac.to_string());
        (uplink, serde_json::to_value(client.wireless).expect("JSON"))
    };

    // With no uplink from Integration, or one not in its device list,
    // the station's own is all there is.
    for uplink in [Some(10), None, Some(12)] {
        let (on, radio) = merged("WIRELESS", uplink, Some(OLD));
        assert_eq!(on.as_deref(), Some(OLD), "{uplink:?}");
        assert_eq!(radio["signal_dbm"], -52, "{uplink:?}");
        assert_eq!(radio["bssid"], OLD, "{uplink:?}");
    }
    let (on, radio) = merged("WIRELESS", Some(11), Some(OLD));
    assert_eq!(on.as_deref(), Some(NEW));
    assert_eq!(
        radio,
        serde_json::json!({
            "ssid": "Studio", "bssid": null, "channel": null, "frequency_ghz": null,
            "signal_dbm": null, "noise_dbm": null, "satisfaction": null,
            "tx_rate_kbps": null, "rx_rate_kbps": null
        })
    );
    // A client that went from WiFi to a cable is on no SSID.
    let (on, radio) = merged("WIRED", Some(11), Some(OLD));
    assert_eq!(on.as_deref(), Some(NEW));
    assert!(radio.is_null(), "{radio}");
    // A station that names no access point contradicts nothing.
    let (on, radio) = merged("WIRELESS", Some(11), None);
    assert_eq!(on.as_deref(), Some(NEW));
    assert_eq!(radio["signal_dbm"], -52);
}

#[test]
fn hybrid_clients_take_the_session_live_rate() {
    let mut clients: Vec<Client> = vec![
        ClientResponse {
            id: uuid::Uuid::from_u128(1),
            name: "selene".into(),
            client_type: "WIRELESS".into(),
            ip_address: None,
            connected_at: None,
            uplink_device_id: None,
            mac_address: Some("3e:bf:ec:41:e9:0d".into()),
            access: serde_json::json!({ "type": "DEFAULT" }),
        }
        .into(),
    ];
    let station = serde_json::from_value(serde_json::json!({
        "_id": "abc", "mac": "3e:bf:ec:41:e9:0d", "tx_bytes-r": 5120, "rx_bytes-r": 880
    }))
    .expect("station");

    super::merge_session_clients(&mut clients, &[], &[station], &[]);

    let rate = clients[0].bandwidth.expect("a live rate");
    assert_eq!((rate.tx_bytes_per_sec, rate.rx_bytes_per_sec), (5120, 880));
}
