use super::{E2eContext, RestoreCommand, assert_success, json_array, json_str_field, stdout_json};

#[test]
fn session_profile_classic_port_forward_lifecycle() {
    let ctx = E2eContext::session();
    let file = tempfile::NamedTempFile::new().expect("request file");
    let file = file.path().to_str().expect("request path");
    let run = |args: &[&str]| {
        let output = ctx
            .cmd()
            .args(["nat", "port-forwards"])
            .args(args)
            .output()
            .expect("CLI");
        assert_success(&output, "classic port forward");
        output
    };
    std::fs::write(
        file,
        include_str!("../../skill/examples/classic-port-forward.json"),
    )
    .expect("create request");
    let created = stdout_json(&run(&["create", "-F", file, "-o", "json"]));
    let id = json_str_field(&created, "id");
    let restore = RestoreCommand::new(&ctx, &["nat", "port-forwards", "delete", id, "-y"]);
    assert_eq!(created["enabled"], false);
    assert_eq!(created["src_limiting_enabled"], true);
    assert_eq!(created["src_limiting_type"], "ip");
    std::fs::write(file, r#"{"name":"unifly-e2e-edited"}"#).expect("update request");
    run(&["update", id, "-F", file]);
    let updated = stdout_json(&run(&["get", id, "-o", "json"]));
    assert_eq!(updated["name"], "unifly-e2e-edited");
    assert_eq!(updated["src"], "198.51.100.0/24");
    assert_eq!(updated["enabled"], false);
    assert_eq!(updated["src_limiting_enabled"], true);
    assert_eq!(updated["src_limiting_type"], "ip");
    std::fs::write(file, r#"{"src":"203.0.113.0/24"}"#).expect("source update");
    run(&["update", id, "-F", file]);
    let restricted = stdout_json(&run(&["get", id, "-o", "json"]));
    assert_eq!(restricted["src"], "203.0.113.0/24");
    assert_eq!(restricted["src_limiting_enabled"], true);
    assert_eq!(restricted["enabled"], false);
    let listed = || {
        let rows = stdout_json(&run(&["list", "--all", "-o", "json"]));
        json_array(&rows, "port forwards")
            .iter()
            .any(|rule| rule["id"] == id)
    };
    assert!(listed());
    drop(restore);
    assert!(!listed());
}
