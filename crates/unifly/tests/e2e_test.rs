#![cfg(feature = "e2e")]

use std::process::Output;

#[path = "e2e/support.rs"]
mod support;

#[path = "e2e/port_forwards.rs"]
mod port_forwards;

#[path = "e2e/policies.rs"]
mod policies;

use support::{E2E_API_KEY_ENV, E2eContext};

fn assert_modern_stats(rows: &[serde_json::Value], per_device: bool) {
    assert!(
        rows.iter().any(|row| row
            .get("bytes")
            .and_then(serde_json::Value::as_f64)
            .is_some_and(|bytes| bytes > 0.0)),
        "modern fixture must provide populated nonzero traffic"
    );
    for row in rows {
        assert!(
            row.get("duration")
                .and_then(serde_json::Value::as_u64)
                .is_some_and(|duration| duration > 0),
            "modern buckets must preserve positive duration: {row}"
        );
        if per_device {
            let mac = json_str_field(row, "mac");
            assert!(
                mac.parse::<unifly_api::model::MacAddress>().is_ok(),
                "modern device identity is a MAC: {mac}"
            );
        }
    }
}

fn stdout_json(output: &std::process::Output) -> serde_json::Value {
    serde_json::from_slice(&output.stdout).expect("command emits JSON")
}

fn stdout_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn assert_success(output: &Output, context: &str) {
    assert!(
        output.status.success(),
        "{context} failed, stderr:\n{}",
        stderr_text(output)
    );
}

fn assert_exit_code(output: &Output, expected: i32, context: &str) {
    assert_eq!(
        output.status.code(),
        Some(expected),
        "{context} exited unexpectedly, stderr:\n{}",
        stderr_text(output)
    );
}

fn json_array<'a>(payload: &'a serde_json::Value, context: &str) -> &'a [serde_json::Value] {
    payload
        .as_array()
        .unwrap_or_else(|| panic!("expected {context} to render a JSON array, got {payload}"))
}

fn json_bool(payload: &serde_json::Value, key: &str) -> bool {
    payload
        .get(key)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or_else(|| panic!("expected boolean field '{key}' in {payload}"))
}

fn bool_arg(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

fn json_str_field<'a>(payload: &'a serde_json::Value, key: &str) -> &'a str {
    payload
        .get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("expected string field '{key}' in {payload}"))
}

fn list_firewall_groups(ctx: &E2eContext) -> Vec<serde_json::Value> {
    let output = ctx.run(&["firewall", "groups", "list", "--all", "-o", "json"]);
    assert_success(&output, "firewall groups list");
    let payload = stdout_json(&output);
    json_array(&payload, "firewall groups list").to_vec()
}

fn find_firewall_group<'a>(
    groups: &'a [serde_json::Value],
    name: &str,
) -> Option<&'a serde_json::Value> {
    groups.iter().find(|group| {
        group
            .get("name")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|value| value == name)
    })
}

fn list_nat_rules_raw(ctx: &E2eContext) -> Vec<serde_json::Value> {
    let path = format!("v2/api/site/{}/nat", ctx.config.site);
    let output = ctx.run(&["api", &path, "-o", "json"]);
    assert_success(&output, "raw api v2 nat list");
    let payload = stdout_json(&output);
    json_array(&payload, "raw api v2 nat list").to_vec()
}

fn strip_jsonc_comments(text: &str) -> String {
    text.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

struct RestoreCommand<'a> {
    ctx: &'a E2eContext,
    args: Vec<String>,
}

impl<'a> RestoreCommand<'a> {
    fn new(ctx: &'a E2eContext, args: &[&str]) -> Self {
        Self {
            ctx,
            args: args.iter().map(ToString::to_string).collect(),
        }
    }
}

impl Drop for RestoreCommand<'_> {
    fn drop(&mut self) {
        let args = self.args.iter().map(String::as_str).collect::<Vec<_>>();
        let _ = self.ctx.run(&args);
    }
}

#[test]
fn session_profile_smoke_test_reads_sysinfo() {
    let ctx = E2eContext::session();

    let output = ctx.run(&["system", "sysinfo", "-o", "json"]);

    assert_success(&output, "system sysinfo");

    let payload = stdout_json(&output);
    assert!(payload.is_object(), "expected JSON object, got {payload}");
}

#[test]
fn session_profile_lists_simulated_devices() {
    let ctx = E2eContext::session();
    let output = ctx.run(&["devices", "list", "--all", "-o", "json"]);

    assert_success(&output, "devices list");

    let payload = stdout_json(&output);
    let devices = json_array(&payload, "devices list");

    assert!(
        !devices.is_empty(),
        "expected simulation mode to expose demo devices"
    );
}

#[test]
fn session_profile_reads_first_device_detail() {
    let ctx = E2eContext::session();

    let list_output = ctx.run(&["devices", "list", "--all", "-o", "json"]);
    assert_success(&list_output, "devices list for detail lookup");
    let list_payload = stdout_json(&list_output);
    let devices = json_array(&list_payload, "devices list");
    let first_device = devices
        .first()
        .expect("expected at least one simulated device for detail lookup");
    let device_id = first_device
        .get("id")
        .or_else(|| first_device.get("mac"))
        .and_then(serde_json::Value::as_str)
        .expect("expected the simulated device to expose an id or mac");

    let detail_output = ctx.run(&["devices", "get", device_id, "-o", "json"]);
    assert_success(&detail_output, "devices get");
    let detail = stdout_json(&detail_output);

    assert_eq!(
        detail
            .get("id")
            .and_then(serde_json::Value::as_str)
            .expect("device detail should include an id"),
        device_id
    );
    assert!(
        detail
            .get("device_type")
            .and_then(serde_json::Value::as_str)
            .is_some(),
        "expected device detail to include a device_type, got {detail}"
    );

    let stats_output = ctx.run(&["devices", "stats", device_id, "-o", "json"]);
    assert_success(&stats_output, "devices stats");
    let stats = stdout_json(&stats_output);
    assert_eq!(
        stats
            .get("id")
            .and_then(serde_json::Value::as_str)
            .expect("device stats should include an id"),
        device_id
    );
    assert!(
        stats
            .get("stats")
            .and_then(serde_json::Value::as_object)
            .is_some(),
        "expected device stats to include a stats object, got {stats}"
    );
}

#[test]
fn session_profile_lists_default_site() {
    let ctx = E2eContext::session();
    let output = ctx.run(&["sites", "list", "--all", "-o", "json"]);

    assert_success(&output, "sites list");

    let payload = stdout_json(&output);
    let sites = json_array(&payload, "sites list");

    assert!(
        sites.iter().any(|site| {
            site.get("name")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|name| name == "Default" || name == "default")
        }),
        "expected the default site to be present, got {}",
        stdout_text(&output)
    );
}

#[test]
fn session_profile_raw_api_sysinfo_returns_json() {
    let ctx = E2eContext::session();
    let path = format!("api/s/{}/stat/sysinfo", ctx.config.site);
    let output = ctx
        .cmd()
        .args(["api", &path, "-o", "json"])
        .output()
        .expect("execute raw sysinfo command");

    assert_success(&output, "raw api sysinfo");

    let payload = stdout_json(&output);
    assert!(payload.is_object(), "expected JSON object, got {payload}");
}

#[test]
fn session_profile_output_formats_render_cleanly() {
    let ctx = E2eContext::session();

    let table = ctx.run(&["sites", "list", "--all"]);
    assert_success(&table, "sites list table output");
    assert!(stdout_text(&table).contains("default") || stdout_text(&table).contains("Default"));

    let yaml = ctx.run(&["sites", "list", "--all", "-o", "yaml"]);
    assert_success(&yaml, "sites list yaml output");
    assert!(stdout_text(&yaml).contains("name:"));

    let plain = ctx.run(&["sites", "list", "--all", "-o", "plain"]);
    assert_success(&plain, "sites list plain output");
    assert_ne!(stdout_text(&plain).trim(), "");
}

#[test]
fn session_profile_reports_system_health_subsystems() {
    let ctx = E2eContext::session();

    let output = ctx.run(&["system", "health", "-o", "json"]);
    assert_success(&output, "system health");

    let payload = stdout_json(&output);
    let health = json_array(&payload, "system health");
    assert!(
        !health.is_empty(),
        "expected system health to return subsystem entries"
    );

    for subsystem in ["lan", "wlan", "wan", "vpn", "www"] {
        assert!(
            health.iter().any(|entry| {
                entry
                    .get("subsystem")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|value| value == subsystem)
            }),
            "expected system health to include subsystem '{subsystem}', got {}",
            stdout_text(&output)
        );
    }
}

#[test]
fn session_profile_lists_pending_devices() {
    let ctx = E2eContext::session();

    let output = ctx.run(&["devices", "pending", "--all", "-o", "json"]);
    assert_success(&output, "devices pending");

    let payload = stdout_json(&output);
    let pending = json_array(&payload, "devices pending");
    if std::env::var("UNIFLY_E2E_SIMULATION").as_deref() == Ok("1") {
        assert!(
            !pending.is_empty(),
            "simulation fixture must expose a pending device"
        );
    }
    let inventory = ctx.run(&["devices", "list", "--all", "-o", "json"]);
    assert_success(&inventory, "device inventory for pending comparison");
    let inventory_payload = stdout_json(&inventory);
    let devices = json_array(&inventory_payload, "device inventory");
    assert!(
        !devices.is_empty(),
        "fixture must expose adopted or pending devices"
    );
    let expected: std::collections::BTreeSet<_> = devices
        .iter()
        .filter(|device| {
            device.get("state").and_then(serde_json::Value::as_str) == Some("PendingAdoption")
        })
        .map(|device| json_str_field(device, "mac"))
        .collect();
    let actual: std::collections::BTreeSet<_> = pending
        .iter()
        .map(|device| json_str_field(device, "mac"))
        .collect();
    assert_eq!(
        actual, expected,
        "pending list must match the populated inventory"
    );
    assert!(
        pending.iter().all(|device| {
            device
                .get("state")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|state| state == "PendingAdoption")
        }),
        "expected pending devices to remain in PendingAdoption, got {}",
        stdout_text(&output)
    );
}

#[test]
fn session_profile_lists_session_settings_and_export() {
    let ctx = E2eContext::session();

    let settings_output = ctx.run(&["settings", "list", "-o", "json"]);
    assert_success(&settings_output, "settings list");
    let settings_payload = stdout_json(&settings_output);
    let settings = json_array(&settings_payload, "settings list");

    for key in ["dpi", "teleport", "magic_site_to_site_vpn"] {
        assert!(
            settings.iter().any(|setting| {
                setting
                    .get("key")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|value| value == key)
            }),
            "expected settings list to include '{key}', got {}",
            stdout_text(&settings_output)
        );
    }

    let export = ctx.run(&["settings", "export", "-o", "json"]);
    assert_success(&export, "settings export");
    let export_payload = stdout_json(&export);
    let exported = json_array(&export_payload, "settings export");
    assert!(
        exported.iter().any(|setting| {
            setting
                .get("key")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|value| value == "dpi")
        }),
        "expected settings export to include dpi, got {}",
        stdout_text(&export)
    );
}

#[test]
fn session_profile_reads_dpi_setting() {
    let ctx = E2eContext::session();

    let output = ctx.run(&["settings", "get", "dpi", "-o", "json"]);
    assert_success(&output, "settings get dpi");

    let payload = stdout_json(&output);
    assert_eq!(
        payload
            .get("key")
            .and_then(serde_json::Value::as_str)
            .expect("dpi setting should include a key"),
        "dpi"
    );
    assert!(json_bool(&payload, "enabled"));
    assert!(json_bool(&payload, "fingerprintingEnabled"));
}

#[test]
fn session_profile_can_toggle_dpi_setting() {
    let ctx = E2eContext::session();

    let initial = ctx.run(&["settings", "get", "dpi", "-o", "json"]);
    assert_success(&initial, "settings get dpi before toggle");
    let initial_payload = stdout_json(&initial);
    let original_enabled = json_bool(&initial_payload, "enabled");
    let toggled_enabled = !original_enabled;
    let restore = RestoreCommand::new(
        &ctx,
        &[
            "settings",
            "set",
            "dpi",
            "enabled",
            bool_arg(original_enabled),
        ],
    );

    let update = ctx.run(&[
        "settings",
        "set",
        "dpi",
        "enabled",
        bool_arg(toggled_enabled),
    ]);
    assert_success(&update, "settings set dpi enabled");

    let after = ctx.run(&["settings", "get", "dpi", "-o", "json"]);
    assert_success(&after, "settings get dpi after toggle");
    let after_payload = stdout_json(&after);
    assert_eq!(json_bool(&after_payload, "enabled"), toggled_enabled);

    drop(restore);
}

#[test]
fn session_profile_lists_session_vpn_settings() {
    let ctx = E2eContext::session();

    let output = ctx.run(&["vpn", "settings", "list", "--all", "-o", "json"]);
    assert_success(&output, "vpn settings list");

    let payload = stdout_json(&output);
    let settings = json_array(&payload, "vpn settings list");

    for key in ["magic_site_to_site_vpn", "peer_to_peer", "teleport"] {
        assert!(
            settings.iter().any(|setting| {
                setting
                    .get("key")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|value| value == key)
            }),
            "expected vpn settings list to include '{key}', got {}",
            stdout_text(&output)
        );
    }
}

#[test]
fn session_profile_can_toggle_teleport_vpn_setting() {
    let ctx = E2eContext::session();

    let initial = ctx.run(&["vpn", "settings", "get", "teleport", "-o", "json"]);
    assert_success(&initial, "vpn settings get teleport before toggle");
    let initial_payload = stdout_json(&initial);
    let original_enabled = json_bool(&initial_payload, "enabled");
    let toggled_enabled = !original_enabled;
    let restore = RestoreCommand::new(
        &ctx,
        &[
            "vpn",
            "settings",
            "set",
            "teleport",
            "--enabled",
            bool_arg(original_enabled),
        ],
    );

    let update = ctx.run(&[
        "vpn",
        "settings",
        "set",
        "teleport",
        "--enabled",
        bool_arg(toggled_enabled),
    ]);
    assert_success(&update, "vpn settings set teleport");

    let after = ctx.run(&["vpn", "settings", "get", "teleport", "-o", "json"]);
    assert_success(&after, "vpn settings get teleport after toggle");
    let after_payload = stdout_json(&after);
    assert_eq!(json_bool(&after_payload, "enabled"), toggled_enabled);

    drop(restore);
}

#[test]
fn session_profile_lists_empty_nat_and_vpn_collections() {
    let ctx = E2eContext::session();

    for args in [
        ["nat", "policies", "list", "--all", "-o", "json"],
        ["vpn", "clients", "list", "--all", "-o", "json"],
        ["vpn", "connections", "list", "--all", "-o", "json"],
        ["vpn", "remote-access", "list", "--all", "-o", "json"],
        ["vpn", "site-to-site", "list", "--all", "-o", "json"],
    ] {
        let output = ctx.run(&args);
        let context = args.join(" ");
        assert_success(&output, &context);

        let payload = stdout_json(&output);
        let values = json_array(&payload, &context);
        assert!(
            values.is_empty(),
            "expected '{context}' to be empty in simulation mode, got {}",
            stdout_text(&output)
        );
    }
}

#[test]
fn session_profile_renders_session_observability_collections() {
    let ctx = E2eContext::session();

    for args in [
        &["events", "list", "-o", "json"][..],
        &["clients", "list", "--all", "-o", "json"][..],
        &["stats", "client", "-o", "json"][..],
        &["stats", "gateway", "-o", "json"][..],
        &["wifi", "neighbors", "--all", "-o", "json"][..],
    ] {
        let output = ctx.run(args);
        let context = args.join(" ");
        assert_success(&output, &context);

        let payload = stdout_json(&output);
        let values = json_array(&payload, &context);
        assert!(
            values.iter().all(serde_json::Value::is_object),
            "expected '{context}' to render an array of JSON objects, got {}",
            stdout_text(&output)
        );
    }
}

#[test]
fn session_profile_lists_empty_session_reference_collections() {
    let ctx = E2eContext::session();

    for args in [
        &["devices", "tags", "--all", "-o", "json"][..],
        &["clients", "reservations", "--all", "-o", "json"][..],
        &["system", "backup", "list", "-o", "json"][..],
    ] {
        let output = ctx.run(args);
        let context = args.join(" ");
        assert_success(&output, &context);

        let payload = stdout_json(&output);
        let values = json_array(&payload, &context);
        assert!(
            values.is_empty(),
            "expected '{context}' to be empty in simulation mode, got {}",
            stdout_text(&output)
        );
    }
}

#[test]
fn session_profile_renders_stats_and_wifi_channel_data() {
    let ctx = E2eContext::session();
    let modern = ctx.modern_stats();

    let site_stats = ctx.run(&["stats", "site", "-o", "json"]);
    assert_success(&site_stats, "stats site");
    let site_payload = stdout_json(&site_stats);
    let site_values = json_array(&site_payload, "stats site");
    let first_site = site_values
        .first()
        .expect("expected stats site to return at least one datapoint");
    if modern {
        assert_modern_stats(site_values, false);
    } else {
        assert_eq!(json_str_field(first_site, "o"), "site");
    }
    assert!(
        first_site
            .get("time")
            .and_then(serde_json::Value::as_i64)
            .is_some(),
        "expected stats site rows to include a numeric timestamp, got {first_site}"
    );

    let device_stats = ctx.run(&["stats", "device", "-o", "json"]);
    assert_success(&device_stats, "stats device");
    let device_payload = stdout_json(&device_stats);
    let device_values = json_array(&device_payload, "stats device");
    let first_device = device_values
        .first()
        .expect("expected stats device to return at least one datapoint");
    if modern {
        assert_modern_stats(device_values, true);
    } else {
        assert!(
            first_device
                .get("oid")
                .and_then(serde_json::Value::as_str)
                .is_some(),
            "legacy device history must include oid: {first_device}"
        );
    }

    for group_by in ["by-cat", "by-app"] {
        let output = ctx.run(&["stats", "dpi", "--group-by", group_by, "-o", "json"]);
        let context = format!("stats dpi --group-by {group_by}");
        assert_success(&output, &context);
        let payload = stdout_json(&output);
        let values = json_array(&payload, &context);
        if !modern {
            assert!(
                !values.is_empty(),
                "legacy simulation must populate DPI: {context}"
            );
        } else if values.is_empty() {
            eprintln!("DPI shape verified; modern fixture has no populated {group_by} data");
        }
        assert!(
            values.iter().all(serde_json::Value::is_object),
            "expected '{context}' to return JSON objects, got {}",
            stdout_text(&output)
        );
    }

    let channels = ctx.run(&["wifi", "channels", "-o", "json"]);
    assert_success(&channels, "wifi channels");
    let channel_payload = stdout_json(&channels);
    let channel_rows = json_array(&channel_payload, "wifi channels");

    for band in ["2.4 GHz", "5 GHz", "6 GHz"] {
        assert!(
            channel_rows.iter().any(|row| {
                row.get("band")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|value| value == band)
            }),
            "expected wifi channels to include '{band}', got {}",
            stdout_text(&channels)
        );
    }
}

#[test]
fn session_profile_client_resolution_errors_include_list_guidance() {
    let ctx = E2eContext::session();

    for args in [
        ["clients", "find", "definitely-not-a-client", "-o", "json"],
        ["clients", "get", "aa:bb:cc:dd:ee:ff", "-o", "json"],
        ["clients", "roams", "definitely-not-a-client", "-o", "json"],
        ["clients", "wifi", "definitely-not-a-client", "-o", "json"],
    ] {
        let output = ctx.run(&args);
        let context = args.join(" ");
        assert_exit_code(&output, 4, &context);
        assert!(
            stderr_text(&output).contains("clients list"),
            "expected '{context}' to guide toward clients list, got:\n{}",
            stderr_text(&output)
        );
    }
}

#[test]
fn session_profile_rejects_invalid_stats_time_range() {
    let ctx = E2eContext::session();

    let output = ctx.run(&[
        "stats",
        "site",
        "--start",
        "2026-01-02T00:00:00Z",
        "--end",
        "2026-01-01T00:00:00Z",
        "-o",
        "json",
    ]);

    assert_exit_code(&output, 2, "stats site invalid time range");
    assert!(
        stderr_text(&output).contains("start must be <="),
        "expected validation guidance, got:\n{}",
        stderr_text(&output)
    );
}

#[test]
fn session_profile_destructive_commands_require_yes_in_noninteractive_mode() {
    let ctx = E2eContext::session();
    let list = ctx.run(&["devices", "list", "--all", "-o", "json"]);
    assert_success(&list, "device inventory for confirmation guard");
    let payload = stdout_json(&list);
    let device = json_array(&payload, "device inventory")
        .first()
        .expect("fixture device");
    let mac = json_str_field(device, "mac");

    for args in [
        &["devices", "remove", mac, "-o", "json"][..],
        &["clients", "forget", "aa:bb:cc:dd:ee:ff", "-o", "json"][..],
        &["system", "backup", "delete", "fake.unf", "-o", "json"][..],
    ] {
        let output = ctx.run(args);
        let context = args.join(" ");
        assert_exit_code(&output, 2, &context);
        assert!(
            stderr_text(&output).contains("Use --yes (-y)"),
            "expected '{context}' to require explicit confirmation, got:\n{}",
            stderr_text(&output)
        );
    }
    let unchanged = ctx.run(&["devices", "get", mac, "-o", "json"]);
    assert_success(
        &unchanged,
        "confirmation rejection must preserve the device",
    );
}

#[test]
fn session_profile_wrong_credentials_fail_with_auth_exit_code() {
    let ctx = E2eContext::session_with_password("not-the-right-password");
    let output = ctx.run(&["system", "sysinfo", "-o", "json"]);

    assert_eq!(
        output.status.code(),
        Some(3),
        "stderr:\n{}",
        stderr_text(&output)
    );
    assert!(
        stderr_text(&output).contains("Authentication failed"),
        "expected auth failure, got:\n{}",
        stderr_text(&output)
    );
}

#[test]
fn session_profile_firewall_group_crud_round_trip() {
    let ctx = E2eContext::session();
    let name = "e2e-fwg-crud";

    // A failed earlier run against a still-running container may have left
    // the group behind; remove it so the create below starts clean.
    if let Some(stale) = find_firewall_group(&list_firewall_groups(&ctx), name) {
        let stale_id = json_str_field(stale, "id").to_string();
        let _ = ctx.run(&["firewall", "groups", "delete", &stale_id, "-y"]);
    }

    let create = ctx.run(&[
        "firewall",
        "groups",
        "create",
        "--name",
        name,
        "--type",
        "port-group",
        "--members",
        "80,443",
    ]);
    assert_success(&create, "firewall groups create");
    assert!(
        stderr_text(&create).contains("Firewall group created"),
        "expected create confirmation on stderr, got:\n{}",
        stderr_text(&create)
    );

    let groups = list_firewall_groups(&ctx);
    let created = find_firewall_group(&groups, name)
        .unwrap_or_else(|| panic!("expected created group '{name}' in list, got {groups:?}"));
    let id = json_str_field(created, "id").to_string();
    let restore = RestoreCommand::new(&ctx, &["firewall", "groups", "delete", &id, "-y"]);

    assert_eq!(json_str_field(created, "group_type"), "port-group");
    assert!(
        !json_str_field(created, "external_id").is_empty(),
        "expected the controller to assign an external_id UUID, got {created}"
    );
    assert_eq!(
        created.get("group_members"),
        Some(&serde_json::json!(["80", "443"])),
        "expected the created group to carry its members"
    );

    let update = ctx.run(&[
        "firewall",
        "groups",
        "update",
        &id,
        "--members",
        "8080,8443,9000",
    ]);
    assert_success(&update, "firewall groups update");

    let get = ctx.run(&["firewall", "groups", "get", &id, "-o", "json"]);
    assert_success(&get, "firewall groups get after update");
    let detail = stdout_json(&get);
    assert_eq!(json_str_field(&detail, "name"), name);
    assert_eq!(
        detail.get("group_members"),
        Some(&serde_json::json!(["8080", "8443", "9000"])),
        "expected update to replace the member list, got {detail}"
    );

    let delete = ctx.run(&["firewall", "groups", "delete", &id, "-y"]);
    assert_success(&delete, "firewall groups delete");

    let after = list_firewall_groups(&ctx);
    assert!(
        find_firewall_group(&after, name).is_none(),
        "expected group '{name}' to be gone after delete, got {after:?}"
    );

    drop(restore);
}

// NAT create/update/delete are session-backed and the simulated controller
// accepts them even though its only gateway sits in PendingAdoption, so
// this exercises the full lifecycle rather than a rejection contract.
// `nat policies list` cannot observe the result in session auth mode: the
// session-only refresh path (`refresh_session_snapshot` in
// `unifly-api/src/controller/refresh.rs`) fills the NAT collection with an
// empty vec, so persistence is asserted through the raw v2 endpoint via
// `unifly api`. Create/update/delete resolve against the live endpoint and
// are unaffected.
#[test]
fn session_profile_nat_policy_lifecycle() {
    let ctx = E2eContext::session();
    let name = "e2e-nat-lifecycle";

    // Remove a stale rule from a failed earlier run against a still-running
    // container so the create below starts clean.
    for rule in &list_nat_rules_raw(&ctx) {
        if rule.get("description").and_then(serde_json::Value::as_str) == Some(name) {
            let stale_id = json_str_field(rule, "_id").to_string();
            let _ = ctx.run(&["nat", "policies", "delete", &stale_id, "-y"]);
        }
    }

    let create = ctx.run(&[
        "nat",
        "policies",
        "create",
        "--name",
        name,
        "--type",
        "masquerade",
        "--protocol",
        "all",
        "--src-address",
        "203.0.113.0/24",
    ]);
    assert_success(&create, "nat policies create");
    assert!(
        stderr_text(&create).contains("NAT policy created"),
        "expected create confirmation on stderr, got:\n{}",
        stderr_text(&create)
    );

    let rules = list_nat_rules_raw(&ctx);
    let created = rules
        .iter()
        .find(|rule| rule.get("description").and_then(serde_json::Value::as_str) == Some(name))
        .unwrap_or_else(|| panic!("expected created NAT rule '{name}' on the wire, got {rules:?}"));
    assert_eq!(json_str_field(created, "type"), "MASQUERADE");
    assert!(json_bool(created, "enabled"));
    let id = json_str_field(created, "_id").to_string();

    // The session refresh snapshot now carries NAT rules, so the CLI list
    // path must see the rule too (it was invisible before the fix that
    // stopped refresh_session_snapshot hardcoding an empty NAT vec).
    let listed = ctx.run(&["nat", "policies", "list", "--all", "-o", "json"]);
    assert_success(&listed, "nat policies list");
    let listed_payload = stdout_json(&listed);
    let listed_rules = json_array(&listed_payload, "nat policies list");
    assert!(
        listed_rules.iter().any(|rule| {
            rule.get("id").and_then(serde_json::Value::as_str) == Some(id.as_str())
        }),
        "expected created NAT rule {id} in `nat policies list` output, got {listed_rules:?}"
    );
    let restore = RestoreCommand::new(&ctx, &["nat", "policies", "delete", &id, "-y"]);

    let update = ctx.run(&["nat", "policies", "update", &id, "--enabled", "false"]);
    assert_success(&update, "nat policies update");

    let after_update = list_nat_rules_raw(&ctx);
    let updated = after_update
        .iter()
        .find(|rule| rule.get("_id").and_then(serde_json::Value::as_str) == Some(id.as_str()))
        .unwrap_or_else(|| {
            panic!("expected NAT rule {id} to survive the update, got {after_update:?}")
        });
    assert!(
        !json_bool(updated, "enabled"),
        "expected update to disable the rule, got {updated}"
    );

    let delete = ctx.run(&["nat", "policies", "delete", &id, "-y"]);
    assert_success(&delete, "nat policies delete");

    let after_delete = list_nat_rules_raw(&ctx);
    assert!(
        after_delete
            .iter()
            .all(|rule| rule.get("_id").and_then(serde_json::Value::as_str) != Some(id.as_str())),
        "expected NAT rule {id} to be gone after delete, got {after_delete:?}"
    );

    drop(restore);
}

// The simulated switches stay in PendingAdoption and report no port_table,
// so the port read path yields well-formed empty collections rather than
// rows. The shape assertions below hold for both the observed empty state
// and an adopted switch with real port rows.
#[test]
fn session_profile_switch_ports_read_path_is_well_formed() {
    let ctx = E2eContext::session();

    let list_output = ctx.run(&["devices", "list", "--all", "-o", "json"]);
    assert_success(&list_output, "devices list for switch lookup");
    let list_payload = stdout_json(&list_output);
    let devices = json_array(&list_payload, "devices list");
    let switch = devices
        .iter()
        .find(|device| {
            device
                .get("device_type")
                .and_then(serde_json::Value::as_str)
                == Some("Switch")
        })
        .expect("expected simulation mode to expose at least one switch");
    let mac = json_str_field(switch, "mac").to_string();

    let ports = ctx.run(&["devices", "ports", &mac, "-o", "json"]);
    assert_success(&ports, "devices ports");
    let ports_payload = stdout_json(&ports);
    let port_rows = json_array(&ports_payload, "devices ports");
    assert!(
        port_rows.iter().all(|row| {
            row.get("index")
                .and_then(serde_json::Value::as_u64)
                .is_some()
        }),
        "expected every port row to carry a numeric index, got {}",
        stdout_text(&ports)
    );

    let export = ctx.run(&["devices", "ports-export", &mac, "--all"]);
    assert_success(&export, "devices ports-export");
    let stripped = strip_jsonc_comments(&stdout_text(&export));
    let export_payload: serde_json::Value = serde_json::from_str(&stripped).unwrap_or_else(|err| {
        panic!(
            "expected ports-export to parse as JSON after comment stripping ({err}), got:\n{}",
            stdout_text(&export)
        )
    });
    let exported_ports = export_payload
        .get("ports")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("expected a top-level ports array, got {export_payload}"));
    assert!(
        exported_ports.iter().all(|entry| {
            entry
                .get("index")
                .and_then(serde_json::Value::as_u64)
                .is_some()
        }),
        "expected every exported port entry to carry a numeric index, got {}",
        stdout_text(&export)
    );
}

#[test]
fn session_profile_integration_commands_surface_unsupported() {
    let ctx = E2eContext::session();
    let output = ctx.run(&["networks", "list", "--all", "-o", "json"]);

    assert_eq!(
        output.status.code(),
        Some(5),
        "stderr:\n{}",
        stderr_text(&output)
    );
    assert!(
        stderr_text(&output).contains("Integration API"),
        "expected integration guidance, got:\n{}",
        stderr_text(&output)
    );
}

// ── Integration API lane ────────────────────────────────────────────
//
// These tests exercise the modern Integration API (REST, X-API-KEY)
// against a real controller. The simulation image used for the session
// lane cannot provision an Integration key (key auth is backed by the
// UniFi OS account subsystem, which the bare Network Application does not
// ship), so each test skips unless `UNIFLY_E2E_API_KEY` is set. When a
// maintainer points the suite at a real UniFi OS controller with a key,
// the lane gives live coverage of the wire shapes that wiremock fixtures
// only assume. See `CONTRIBUTING.md` for the provisioning investigation.

/// A per-test unique suffix, so parallel-unfriendly create names never
/// collide with each other or with leftovers from an aborted run.
fn unique_suffix() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    format!("{}-{nanos}", std::process::id())
}

/// List an Integration collection as JSON, asserting it renders an array
/// of objects. Returns the decoded rows for follow-up lookups.
fn integration_list(ctx: &E2eContext, args: &[&str]) -> Vec<serde_json::Value> {
    let output = ctx.run(args);
    let context = args.join(" ");
    assert_success(&output, &context);
    let payload = stdout_json(&output);
    let values = json_array(&payload, &context);
    assert!(
        values.iter().all(serde_json::Value::is_object),
        "expected '{context}' to render an array of JSON objects, got {}",
        stdout_text(&output)
    );
    values.to_vec()
}

/// Find a record whose string `field` equals `want`.
fn find_by_field<'a>(
    rows: &'a [serde_json::Value],
    field: &str,
    want: &str,
) -> Option<&'a serde_json::Value> {
    rows.iter().find(|row| {
        row.get(field)
            .and_then(serde_json::Value::as_str)
            .is_some_and(|value| value == want)
    })
}

/// Delete every record in an Integration collection whose string `field`
/// satisfies `is_leftover`. Test records carry a fixed prefix plus a
/// unique suffix, so an exact-name lookup can never find a previous run's
/// leftover; sweeping by prefix also reclaims a record leaked when a run
/// aborts between create and registering its cleanup guard.
fn sweep_leftovers(
    ctx: &E2eContext,
    list_args: &[&str],
    delete_args: &[&str],
    field: &str,
    is_leftover: impl Fn(&str) -> bool,
) {
    for row in integration_list(ctx, list_args) {
        let matches = row
            .get(field)
            .and_then(serde_json::Value::as_str)
            .is_some_and(&is_leftover);
        if matches {
            let id = json_str_field(&row, "id").to_string();
            let mut args = delete_args.to_vec();
            args.extend([id.as_str(), "-y"]);
            let _ = ctx.run(&args);
        }
    }
}

#[test]
fn integration_profile_lists_config_collections() {
    let Some(ctx) = E2eContext::integration() else {
        eprintln!("skipping: {E2E_API_KEY_ENV} not set");
        return;
    };

    for args in [
        &["dns", "list", "--all", "-o", "json"][..],
        &["firewall", "policies", "list", "--all", "-o", "json"][..],
        &["firewall", "zones", "list", "--all", "-o", "json"][..],
        &["wifi", "list", "--all", "-o", "json"][..],
        &["acl", "list", "--all", "-o", "json"][..],
        &["traffic-lists", "list", "--all", "-o", "json"][..],
    ] {
        integration_list(&ctx, args);
    }
}

#[test]
fn integration_profile_reads_network_detail() {
    let Some(ctx) = E2eContext::integration() else {
        eprintln!("skipping: {E2E_API_KEY_ENV} not set");
        return;
    };

    let networks = integration_list(&ctx, &["networks", "list", "--all", "-o", "json"]);
    let Some(first) = networks.first() else {
        eprintln!("skipping network detail: controller exposes no networks");
        return;
    };
    let id = json_str_field(first, "id").to_string();

    // The list endpoint returns summary rows; `get` fetches each network
    // individually to fill in the ipv4 configuration (see the networks
    // field-name gotcha in AGENTS.md).
    let detail = ctx.run(&["networks", "get", &id, "-o", "json"]);
    assert_success(&detail, "networks get");
    let payload = stdout_json(&detail);
    assert_eq!(
        payload.get("id").and_then(serde_json::Value::as_str),
        Some(id.as_str()),
        "expected networks get to echo the requested id, got {payload}"
    );
}

#[test]
fn integration_profile_dns_a_record_round_trip() {
    let Some(ctx) = E2eContext::integration() else {
        eprintln!("skipping: {E2E_API_KEY_ENV} not set");
        return;
    };

    let domain = format!("e2e-{}.unifly.test", unique_suffix());
    let value = "192.0.2.10";

    let find_domain = |ctx: &E2eContext| -> Option<serde_json::Value> {
        let rows = integration_list(ctx, &["dns", "list", "--all", "-o", "json"]);
        find_by_field(&rows, "domain", &domain).cloned()
    };

    sweep_leftovers(
        &ctx,
        &["dns", "list", "--all", "-o", "json"],
        &["dns", "delete"],
        "domain",
        |d| d.starts_with("e2e-") && d.ends_with(".unifly.test"),
    );

    let create = ctx.run(&[
        "dns",
        "create",
        "--record-type",
        "a",
        "--domain",
        &domain,
        "--value",
        value,
    ]);
    assert_success(&create, "dns create");

    let created = find_domain(&ctx)
        .unwrap_or_else(|| panic!("expected created DNS record for '{domain}' in list"));
    let id = json_str_field(&created, "id").to_string();
    let restore = RestoreCommand::new(&ctx, &["dns", "delete", &id, "-y"]);

    let get = ctx.run(&["dns", "get", &id, "-o", "json"]);
    assert_success(&get, "dns get");
    let detail = stdout_json(&get);
    // The round trip succeeding at all proves the `A_RECORD` wire token
    // was accepted (bug #27 sent the bare `A` form, which the API
    // rejects); the decoded record type confirms the mapping both ways.
    assert_eq!(
        detail
            .get("policy_type")
            .and_then(serde_json::Value::as_str),
        Some("ARecord"),
        "expected the created record to decode as an A record, got {detail}"
    );
    assert_eq!(json_str_field(&detail, "domain"), domain);
    assert_eq!(json_str_field(&detail, "value"), value);

    let delete = ctx.run(&["dns", "delete", &id, "-y"]);
    assert_success(&delete, "dns delete");
    assert!(
        find_domain(&ctx).is_none(),
        "expected DNS record '{domain}' to be gone after delete"
    );

    drop(restore);
}

#[test]
fn integration_profile_firewall_policy_port_range_round_trip() {
    let Some(ctx) = E2eContext::integration() else {
        eprintln!("skipping: {E2E_API_KEY_ENV} not set");
        return;
    };

    let zones = integration_list(&ctx, &["firewall", "zones", "list", "--all", "-o", "json"]);
    if zones.len() < 2 {
        eprintln!(
            "skipping firewall policy round trip: need two zones, got {}",
            zones.len()
        );
        return;
    }
    // Internal to External always admits an allow policy on a stock
    // controller; fall back to the first two zones when those names are
    // absent (renamed or localized zones).
    let zone_id = |name: &str, fallback: usize| -> String {
        let zone = find_by_field(&zones, "name", name).unwrap_or(&zones[fallback]);
        json_str_field(zone, "id").to_string()
    };
    let source_zone = zone_id("Internal", 0);
    let dest_zone = zone_id("External", 1);
    assert_ne!(
        source_zone, dest_zone,
        "expected two distinct zones for the policy, got {zones:?}"
    );

    let name = format!("e2e-fwp-{}", unique_suffix());
    let port_range = "8000-9000";

    let find_policy = |ctx: &E2eContext| -> Option<serde_json::Value> {
        let rows = integration_list(
            ctx,
            &["firewall", "policies", "list", "--all", "-o", "json"],
        );
        find_by_field(&rows, "name", &name).cloned()
    };

    sweep_leftovers(
        &ctx,
        &["firewall", "policies", "list", "--all", "-o", "json"],
        &["firewall", "policies", "delete"],
        "name",
        |n| n.starts_with("e2e-fwp-"),
    );

    let create = ctx.run(&[
        "firewall",
        "policies",
        "create",
        "--name",
        &name,
        "--enabled",
        "false",
        "--action",
        "allow",
        "--source-zone",
        &source_zone,
        "--dest-zone",
        &dest_zone,
        "--dst-port",
        port_range,
    ]);
    assert_success(&create, "firewall policies create");

    let created = find_policy(&ctx)
        .unwrap_or_else(|| panic!("expected created firewall policy '{name}' in list"));
    let id = json_str_field(&created, "id").to_string();
    let restore = RestoreCommand::new(&ctx, &["firewall", "policies", "delete", &id, "-y"]);

    let get = ctx.run(&["firewall", "policies", "get", &id, "-o", "json"]);
    assert_success(&get, "firewall policies get");
    let detail = stdout_json(&get);
    // The controller must accept the numeric start/stop write shape and
    // return the same range. Port-bearing filter variants all nest their
    // normalized values under ports.
    assert_eq!(
        detail.pointer("/destination/filter/ports/items"),
        Some(&serde_json::json!([port_range])),
        "expected the policy to round-trip its destination port range, got {detail}"
    );

    let renamed = format!("{name}-edited");
    let update = ctx.run(&[
        "firewall",
        "policies",
        "update",
        &id,
        "--action",
        "block",
        "--name",
        &renamed,
        "--description",
        "round trip",
    ]);
    assert_success(&update, "change firewall action and labels");
    let get = ctx.run(&["firewall", "policies", "get", &id, "-o", "json"]);
    assert_success(&get, "read updated policy");
    let updated = stdout_json(&get);
    assert_eq!(updated["enabled"], false);
    assert_eq!(updated["action"], "Block");
    assert_eq!(updated["name"], renamed);
    assert_eq!(updated["description"], "round trip");
    assert_eq!(updated["destination"], detail["destination"]);

    let delete = ctx.run(&["firewall", "policies", "delete", &id, "-y"]);
    assert_success(&delete, "firewall policies delete");
    assert!(
        !integration_list(
            &ctx,
            &["firewall", "policies", "list", "--all", "-o", "json"]
        )
        .iter()
        .any(|policy| policy["id"] == id),
        "expected firewall policy '{name}' to be gone after delete"
    );

    drop(restore);
}
