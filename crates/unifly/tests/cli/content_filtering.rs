use predicates::prelude::*;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{mock_api_key_controller, mock_cmd};

async fn controller(suffix: &str, body: Value) -> MockServer {
    let server = mock_api_key_controller().await;
    Mock::given(method("GET"))
        .and(path(format!(
            "/proxy/network/v2/api/site/default/content-filtering{suffix}"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn categories_return_the_controllers_list() {
    let categories = json!(["ADVERTISEMENT", "MALWARE", "FAMILY"]);
    let server = controller("/categories", categories.clone()).await;
    let output = mock_cmd(&server)
        .args(["dns", "content-filtering", "categories", "-o", "json"])
        .assert()
        .success();
    assert_eq!(
        serde_json::from_slice::<Value>(&output.get_output().stdout).expect("category array"),
        categories
    );
}

#[tokio::test]
async fn filters_keep_extra_fields_but_redact_credentials() {
    let server = controller(
        "",
        json!([
            {"_id": "first", "name": "Guest", "nested": [{"x_password": "secret-text"}]},
            {"id": "other", "name": "Staff"}
        ]),
    )
    .await;
    mock_cmd(&server)
        .args([
            "dns",
            "content-filtering",
            "list",
            "--limit",
            "1",
            "-o",
            "json",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("Guest"))
        .stdout(predicate::str::contains("Staff").not())
        .stdout(predicate::str::contains("REDACTED"))
        .stdout(predicate::str::contains("secret-text").not());
}

#[tokio::test]
async fn content_filtering_rejects_invalid_rows_and_wrapped_errors() {
    for (command, suffix, body) in [
        ("list", "", json!({"error": {"message": "unavailable"}})),
        ("list", "", json!([{"name":"lab"}, null])),
        ("categories", "/categories", json!(["FAMILY", {}])),
    ] {
        let server = controller(suffix, body).await;
        mock_cmd(&server)
            .args(["dns", "content-filtering", command, "-o", "json"])
            .assert()
            .failure()
            .stdout("");
    }
}

#[tokio::test]
async fn empty_filter_list_is_valid_but_missing_ids_cannot_be_printed_as_plain() {
    let server = controller("", json!([])).await;
    mock_cmd(&server)
        .args(["dns", "content-filtering", "list", "-o", "json"])
        .assert()
        .success()
        .stdout("[]\n");
    let server = controller("", json!([{"name": "Guest"}])).await;
    mock_cmd(&server)
        .args(["dns", "content-filtering", "list", "-o", "plain"])
        .assert()
        .failure()
        .stdout("")
        .stderr(predicate::str::contains("ID"));
}
