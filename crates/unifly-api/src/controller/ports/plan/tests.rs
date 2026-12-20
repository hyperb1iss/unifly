use std::sync::Arc;

use serde_json::{Value, json};
use url::Url;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{ApplyPortsRequest, MacAddress, plan};
use crate::session::SessionAuth;
use crate::{Controller, ControllerConfig, ControllerPlatform, SessionClient};

fn device() -> Value {
    json!({
        "_id": "switch",
        "mac": "AA-BB-CC-DD-EE-FF",
        "uplink": {"port_idx": 1},
        "port_table": [{"port_idx": 1}, {"port_idx": 3}, {"port_idx": 4}, {"port_idx": 6}],
        "port_overrides": [
            {"port_idx": 1, "name": "core", "tagged_vlan_mgmt":"custom",
             "tagged_networkconf_ids": ["iot"], "custom_field": 12},
            {"port_idx": 3, "name": "old"},
            {"port_idx": 4, "poe_mode": "off"}
        ],
    })
}

fn request(entries: &Value) -> ApplyPortsRequest {
    serde_json::from_value(json!({"ports": entries})).expect("port request")
}

#[test]
fn trunk_omission_preserves_tags_but_empty_and_all_are_explicit() {
    for entry in [
        json!({"index":1,"name":"new","mode":"trunk"}),
        json!({"index":1,"name":"new","mode":"trunk","tagged_all":false}),
    ] {
        let pending = plan(&device(), &[], &request(&json!([entry]))).expect("plan");
        let mut expected = device();
        expected["port_overrides"][0]["name"] = json!("new");
        assert_eq!(json!(pending.overrides), expected["port_overrides"]);
    }
    let clear = request(&json!([{"index":1,"mode":"trunk","tagged_vlans":[]}]));
    let pending = plan(&device(), &[], &clear).expect("plan");
    assert_eq!(pending.overrides[0]["tagged_vlan_mgmt"], "custom");
    assert_eq!(pending.overrides[0]["tagged_networkconf_ids"], json!([]));

    let all = request(&json!([{"index":1,"tagged_all":true}]));
    let pending = plan(&device(), &[], &all).expect("plan");
    assert_eq!(pending.overrides[0]["tagged_vlan_mgmt"], "auto");
    assert!(pending.overrides[0].get("tagged_networkconf_ids").is_none());
}

#[test]
fn no_device_table_or_ambiguous_trunk_is_rejected() {
    let trunk = request(&json!([{"index":1,"mode":"trunk","tagged_all":false}]));
    let mut raw = device();
    raw["port_overrides"][0]["tagged_vlan_mgmt"] = json!("auto");
    assert!(plan(&raw, &[], &trunk).is_err());
    raw["port_overrides"] = json!([]);
    assert!(plan(&raw, &[], &trunk).is_err());
    raw["port_table"] = Value::Null;
    assert!(plan(&raw, &[], &request(&json!([{"index":1,"reset":true}]))).is_err());
}

fn response(data: &Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({"meta":{"rc":"ok"},"data":data}))
}

async fn setup(server: &MockServer) -> (Controller, MacAddress) {
    crate::transport::ensure_crypto_provider();
    let controller = Controller::new(ControllerConfig::default());
    *controller.inner.session_client.lock().await = Some(Arc::new(SessionClient::with_client(
        reqwest::Client::new(),
        Url::parse(&server.uri()).expect("URL"),
        "default".into(),
        ControllerPlatform::ClassicController,
        SessionAuth::Cookie,
    )));
    Mock::given(method("GET"))
        .and(path("/api/s/default/rest/networkconf"))
        .respond_with(response(&json!([{"_id":"iot","name":"IoT","vlan":20}])))
        .mount(server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/s/default/stat/device"))
        .respond_with(response(&json!([device()])))
        .mount(server)
        .await;
    (
        controller,
        MacAddress::try_new("aa:bb:cc:dd:ee:ff").expect("MAC"),
    )
}

#[tokio::test]
async fn preview_invalid_and_unchanged_batches_never_write() {
    let server = MockServer::start().await;
    let (controller, mac) = setup(&server).await;
    Mock::given(method("PUT"))
        .respond_with(response(&json!([])))
        .expect(0)
        .mount(&server)
        .await;
    for bad in [
        json!({"index":2,"reset":true}),
        json!({"index":0}),
        json!({"index":1,"name":"duplicate"}),
        json!({"index":6,"native_vlan":"missing"}),
        json!({"index":99,"name":"phantom"}),
    ] {
        let patch = request(&json!([{"index":1,"name":"new"},bad]));
        assert!(controller.apply_device_ports(&mac, &patch).await.is_err());
    }

    let unchanged = request(&json!([{"index":1,"mode":"trunk","tagged_vlans":["IoT"]},
        {"index":3,"name":"old"},{"index":4},{"index":6,"reset":true}]));
    let summary = controller
        .apply_device_ports(&mac, &unchanged)
        .await
        .expect("no-op");
    assert_eq!(summary.applied + summary.reset, 0);

    let preview = request(&json!([{"index":1,"native_vlan":"IoT"},{"index":3,"reset":true}]));
    let changes = controller
        .preview_device_ports(&mac, &preview)
        .await
        .expect("preview");
    assert_eq!(changes.len(), 2);
    assert!(changes[0].uplink);
    assert_eq!(
        changes[0].after.as_ref().expect("profile").native_vlan_id,
        Some(20)
    );
    assert!(changes[1].after.is_none());
    let different = request(&json!([{"index":1,"name":"unexpected"},{"index":3,"reset":true}]));
    let error = controller
        .apply_device_ports_with_preview(&mac, &different, Some(&changes))
        .await
        .expect_err("stale preview");
    assert!(error.to_string().contains("during confirmation"));
}

#[tokio::test]
async fn one_write_preserves_unrelated_fields_and_checks_every_changed_port() {
    let server = MockServer::start().await;
    let (controller, mac) = setup(&server).await;
    let mut other = device();
    other["_id"] = json!("other");
    other["mac"] = json!("00:11:22:33:44:55");
    let mut saved = device();
    saved["port_overrides"][0]["name"] = json!("new");
    saved["port_overrides"]
        .as_array_mut()
        .expect("list")
        .remove(1);
    Mock::given(method("POST"))
        .and(path("/api/s/default/stat/device"))
        .respond_with(response(&json!([other, device()])))
        .with_priority(1)
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/s/default/stat/device"))
        .respond_with(response(&json!([other, saved])))
        .with_priority(2)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/s/default/rest/device/other"))
        .respond_with(response(&json!([])))
        .expect(0)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/s/default/rest/device/switch"))
        .and(body_json(
            json!({"port_overrides": saved["port_overrides"]}),
        ))
        .respond_with(response(&json!([])))
        .expect(1)
        .mount(&server)
        .await;
    let patch = request(&json!([{"index":1,"mode":"trunk","name":"new"},{"index":3,"reset":true}]));
    let summary = controller
        .apply_device_ports(&mac, &patch)
        .await
        .expect("verified");
    assert_eq!((summary.applied, summary.reset), (1, 1));
}

#[tokio::test]
async fn stale_readback_after_accepted_write_is_an_error() {
    let server = MockServer::start().await;
    let (controller, mac) = setup(&server).await;
    Mock::given(method("PUT"))
        .respond_with(response(&json!([])))
        .expect(2)
        .mount(&server)
        .await;
    for patch in [
        json!([{"index":1,"name":"new"}]),
        json!([{"index":3,"reset":true}]),
    ] {
        let error = controller
            .apply_device_ports(&mac, &request(&patch))
            .await
            .expect_err("stale");
        assert!(
            error.to_string().contains("does not match on readback"),
            "{error}"
        );
    }
}

#[tokio::test]
async fn missing_mismatched_and_duplicate_macs_block_batch_and_single_port_writes() {
    use crate::controller::PortProfileUpdate;

    let mut missing = device();
    missing["mac"] = Value::Null;
    let mut wrong = device();
    wrong["mac"] = json!("00:11:22:33:44:55");
    let mut duplicate = device();
    duplicate["_id"] = json!("other");
    duplicate["mac"] = json!("aabb.ccdd.eeff");

    for rows in [
        json!([missing]),
        json!([wrong]),
        json!([device(), duplicate]),
    ] {
        let server = MockServer::start().await;
        let (controller, mac) = setup(&server).await;
        Mock::given(method("POST"))
            .and(path("/api/s/default/stat/device"))
            .and(body_json(json!({"macs":["aa:bb:cc:dd:ee:ff"]})))
            .respond_with(response(&rows))
            .with_priority(1)
            .expect(3)
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .respond_with(response(&json!([])))
            .expect(0)
            .mount(&server)
            .await;
        let patch = request(&json!([{"index":1,"name":"new"}]));
        assert!(controller.preview_device_ports(&mac, &patch).await.is_err());
        assert!(controller.apply_device_ports(&mac, &patch).await.is_err());
        let update = PortProfileUpdate {
            name: Some("new".into()),
            ..PortProfileUpdate::default()
        };
        assert!(
            controller
                .update_device_port(&mac, 1, &update)
                .await
                .is_err()
        );
    }
}
