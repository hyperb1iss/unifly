use super::{demo_json, demo_stdout};

#[test]
fn inline_trunk_preview_shows_all_tags_and_connected_client() {
    let rows = demo_json(&[
        "devices",
        "port-set",
        "sw-core",
        "1",
        "--mode",
        "trunk",
        "--dry-run",
    ]);
    assert_eq!(rows[0]["before"]["mode"], "access");
    assert_eq!(rows[0]["after"]["tagged_all"], true);
    assert_eq!(rows[0]["connections"][0]["kind"], "client");
}

#[test]
fn file_preview_preserves_restricted_trunk_and_marks_uplink_reset() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("ports.jsonc");
    std::fs::write(
        &file,
        r#"{"ports":[
        // Keep the current tagged networks.
        {"index":22,"name":"new","mode":"trunk","tagged_all":false},
        {"index":25,"reset":true},
    ]}"#,
    )
    .expect("file");
    let args = [
        "devices",
        "port-set",
        "sw-core",
        "-F",
        file.to_str().expect("path"),
        "--dry-run",
    ];
    let rows = demo_json(&args);
    assert_eq!(rows[0]["after"]["tagged_all"], false);
    assert_eq!(
        rows[0]["after"]["tagged_network_names"],
        serde_json::json!(["Studio", "IoT"])
    );
    assert_eq!(rows[0]["connections"][0]["kind"], "device");
    assert_eq!(rows[1]["uplink"], true);
    assert!(rows[1]["after"].is_null());

    let table = demo_stdout(&args);
    for label in ["UPLINK", "Reset to defaults", "Studio,IoT", "sw-lounge"] {
        assert!(table.contains(label), "{table}");
    }
}

#[test]
fn no_op_preview_is_an_empty_list() {
    let rows = demo_json(&[
        "devices",
        "port-set",
        "sw-core",
        "1",
        "--mode",
        "access",
        "--dry-run",
    ]);
    assert_eq!(rows, serde_json::json!([]));
}
