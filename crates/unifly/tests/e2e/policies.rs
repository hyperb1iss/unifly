use serde_json::Value;

use super::{E2eContext, RestoreCommand, assert_success, json_str_field, stdout_json};

const CLIENT: &str = "02:00:00:00:00:21";

fn run(ctx: &E2eContext, group: &[&str], args: &[&str]) -> Value {
    let output = ctx
        .cmd()
        .args(group)
        .args(args)
        .args(["-o", "json"])
        .output()
        .expect("run CLI");
    assert_success(&output, group.last().expect("group"));
    stdout_json(&output)
}

fn exercise(
    ctx: &E2eContext,
    group: &[&str],
    create: &[&str],
    change: &[&str],
    expected: &[(&str, Value)],
) {
    let created = run(ctx, group, &[&["create"][..], create].concat());
    let key = if created.get("_id").is_some() {
        "_id"
    } else {
        "id"
    };
    let id = json_str_field(&created, key);
    let cleanup = RestoreCommand::new(ctx, &[group, &["delete", id, "-y"]].concat());
    if let Some(flag) = created.get("enabled") {
        assert_eq!(flag, false);
    }
    run(ctx, group, &[&["update", id][..], change].concat());
    let saved = run(ctx, group, &["get", id]);
    for (field, value) in expected {
        assert_eq!(saved.pointer(field), Some(value), "{group:?} {field}");
    }
    if let Some(flag) = saved.get("enabled") {
        assert_eq!(flag, false);
    }
    drop(cleanup);
    let listed = run(ctx, group, &["list", "--all"]);
    assert!(
        !listed
            .as_array()
            .expect("records")
            .iter()
            .any(|row| row[key] == id)
    );
}

fn filters_and_groups(ctx: &E2eContext) {
    use serde_json::json;
    exercise(
        ctx,
        &["dns", "content-filtering"],
        &[
            "--name",
            "unifly-e2e-ads",
            "--client",
            CLIENT,
            "--category",
            "ADVERTISEMENT",
        ],
        &["--name", "unifly-e2e-edited"],
        &[
            ("/categories", json!(["ADVERTISEMENT"])),
            ("/client_macs", json!([CLIENT])),
            ("/name", json!("unifly-e2e-edited")),
        ],
    );
    exercise(
        ctx,
        &["traffic-rules", "groups"],
        &["--name", "unifly-e2e-members", "--client", CLIENT],
        &["--name", "unifly-e2e-renamed"],
        &[
            ("/members", json!([CLIENT])),
            ("/name", json!("unifly-e2e-renamed")),
        ],
    );
}

#[test]
fn session_profile_policy_lifecycle() {
    use serde_json::json;
    let ctx = E2eContext::session();
    filters_and_groups(&ctx);
    if std::env::var_os("UNIFLY_E2E_SIMULATION").is_some() {
        exercise(
            &ctx,
            &["traffic-rules"],
            &[
                "--name",
                "unifly-e2e-block",
                "--client",
                CLIENT,
                "--action",
                "block",
                "--app",
                "3",
            ],
            &[
                "--action",
                "allow",
                "--download-kbps",
                "2000",
                "--upload-kbps",
                "1000",
            ],
            &[
                ("/app_ids", json!([3])),
                ("/bandwidth_limit/download_limit_kbps", json!(2000)),
                ("/action", json!("ALLOW")),
            ],
        );
    }
}

#[test]
fn integration_profile_object_policy_lifecycle() {
    use serde_json::json;
    let Some(ctx) = E2eContext::integration() else {
        return;
    };
    filters_and_groups(&ctx);
    exercise(
        &ctx,
        &["traffic-rules", "objects"],
        &[
            "--name",
            "unifly-e2e-object",
            "--client",
            CLIENT,
            "--block-app",
            "3",
            "--download-kbps",
            "10000",
        ],
        &["--upload-kbps", "1000"],
        &[
            ("/secure/internet/apps/values", json!([3])),
            ("/qos/download_limit/limit", json!(10000)),
            ("/qos/upload_limit/limit", json!(1000)),
        ],
    );
}
