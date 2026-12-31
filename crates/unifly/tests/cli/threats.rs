use jiff::Timestamp;
use serde_json::{Value, json};
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, ResponseTemplate};

use super::{mock_api_key_controller, mock_cmd};

const THREATS: &str = "/proxy/network/v2/api/site/default/system-log/threat-alert";

#[tokio::test]
async fn threats_use_the_dedicated_feed_and_page_past_filtered_rows() {
    let server = mock_api_key_controller().await;
    let now = Timestamp::now().as_millisecond() - 1_000;
    for (page, subcategory) in ["SECURITY_FIREWALL", "SECURITY_INTRUSION_PREVENTION"]
        .iter()
        .enumerate()
    {
        Mock::given(method("POST"))
            .and(path(THREATS))
            .and(body_partial_json(json!({
                "pageNumber": page, "sortDirection": "DESCENDING", "sortByField": "TIMESTAMP"
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": [{
                    "id": format!("alert-{page}"), "category": "SECURITY",
                    "subcategory": subcategory, "timestamp": now, "message": "lab alert"
                }],
                "page_number": page, "total_page_count": 2, "total_element_count": 2
            })))
            .expect(1)
            .mount(&server)
            .await;
    }
    let output = mock_cmd(&server)
        .args([
            "events", "threats", "--within", "2", "--limit", "1", "-o", "plain",
        ])
        .assert()
        .success();
    output.stdout("alert-1\n");
    for request in server.received_requests().await.expect("requests") {
        if request.method == "POST" {
            assert_eq!(request.url.path(), THREATS);
            let body: Value = serde_json::from_slice(&request.body).expect("query");
            assert_eq!(
                body["timestampTo"].as_i64().expect("end")
                    - body["timestampFrom"].as_i64().expect("start"),
                7_200_000
            );
        }
    }
}

#[tokio::test]
async fn unsupported_threat_feed_never_falls_back_to_general_history() {
    let server = mock_api_key_controller().await;
    Mock::given(method("POST"))
        .and(path(THREATS))
        .respond_with(ResponseTemplate::new(404))
        .expect(1)
        .mount(&server)
        .await;
    mock_cmd(&server)
        .args([
            "events",
            "threats",
            "--all",
            "--include-firewall",
            "-o",
            "json",
        ])
        .assert()
        .failure()
        .stdout("");
    assert!(
        server
            .received_requests()
            .await
            .expect("requests")
            .iter()
            .all(|request| { request.method == "GET" || request.url.path() == THREATS })
    );
}
