use super::{MOCK_SITE_ID, mock_api_key_controller, mock_cmd};
use predicates::prelude::*;
use serde_json::{Value, json};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const ZONE: &str = "00000000-0000-0000-0000-000000000011";
const LIST: &str = "00000000-0000-0000-0000-000000000012";
const RULE: &str = "00000000-0000-0000-0000-000000000013";

async fn page(server: &MockServer, route: &str, offset: usize, total: usize, data: Vec<Value>) {
    Mock::given(method("GET"))
        .and(path(format!(
            "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/{route}"
        )))
        .and(query_param("offset", offset.to_string()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "offset":offset, "limit":1, "totalCount":total, "count":data.len(), "data":data,
        })))
        .with_priority(1)
        .mount(server)
        .await;
}

async fn controller() -> MockServer {
    let server = mock_api_key_controller().await;
    page(
        &server,
        "firewall/zones",
        0,
        1,
        vec![json!({
            "id":ZONE,"name":"Guest","networkIds":[],"metadata":{}
        })],
    )
    .await;
    page(
        &server,
        "traffic-matching-lists",
        0,
        1,
        vec![json!({
            "id":LIST,"name":"Admin ports","type":"PORT"
        })],
    )
    .await;
    server
}

fn policy() -> Value {
    json!({
        "id":RULE, "name":"Remote access", "enabled":false, "action":{"type":"ALLOW"},
        "source":{"zoneId":ZONE,"trafficFilter":{
            "type":"VPN_SERVER", "vpnServerFilter":{"vpnServerIds":[MOCK_SITE_ID],"matchOpposite":false},
            "portFilter":{"type":"TRAFFIC_MATCHING_LIST","trafficMatchingListId":LIST,"matchOpposite":true}
        }},
        "destination":{"zoneId":ZONE,"trafficFilter":{
            "type":"PORT","portFilter":{"type":"TRAFFIC_MATCHING_LIST","trafficMatchingListId":LIST}
        }}
    })
}

#[tokio::test]
async fn both_endpoints_of_disabled_policies_survive_pagination_without_duplicate_ids() {
    let server = controller().await;
    let other = json!({"id":MOCK_SITE_ID,"name":LIST,"enabled":true,"action":{"type":"BLOCK"},
        "source":{"zoneId":MOCK_SITE_ID},"destination":{"zoneId":MOCK_SITE_ID}});
    page(&server, "firewall/policies", 0, 2, vec![other]).await;
    page(&server, "firewall/policies", 1, 2, vec![policy()]).await;

    for (args, kind) in [
        (vec!["firewall", "zones", "refs", "guest"], "zone"),
        (vec!["traffic-lists", "refs", LIST], "port"),
    ] {
        let result = mock_cmd(&server)
            .args(&args)
            .args(["-o", "json"])
            .assert()
            .success();
        let refs: Value = serde_json::from_slice(&result.get_output().stdout).expect("references");
        assert_eq!(
            refs,
            json!([{"id":RULE,"name":"Remote access","enabled":false,
            "uses":[format!("source.{kind}"),format!("destination.{kind}")]}])
        );
        mock_cmd(&server)
            .args(&args)
            .args(["-o", "plain"])
            .assert()
            .success()
            .stdout(format!("{RULE}\n"));
    }
    assert!(
        server
            .received_requests()
            .await
            .expect("requests")
            .iter()
            .all(|r| r.method == "GET")
    );
}

#[tokio::test]
async fn ip_address_list_is_found_inside_a_compound_endpoint() {
    let server = controller().await;
    let mut rule = policy();
    rule["source"]["trafficFilter"] = json!({"type":"IP_ADDRESS",
        "ipAddressFilter":{"type":"TRAFFIC_MATCHING_LIST","trafficMatchingListId":LIST},
        "portFilter":{"type":"PORTS","items":[{"type":"PORT_NUMBER","value":53}]}
    });
    rule["destination"] = json!({"zoneId":ZONE});
    page(&server, "firewall/policies", 0, 1, vec![rule]).await;
    mock_cmd(&server)
        .args(["traffic-lists", "refs", "Admin ports"])
        .assert()
        .success()
        .stdout(predicate::str::contains("source.ip"));
}

#[tokio::test]
async fn failed_or_incomplete_scans_never_report_an_empty_result() {
    for response in [None, Some(json!({"type":"NEW_FILTER"}))] {
        let server = controller().await;
        if let Some(filter) = response {
            let mut rule = policy();
            rule["source"]["trafficFilter"] = filter;
            page(&server, "firewall/policies", 0, 1, vec![rule]).await;
        } else {
            Mock::given(method("GET"))
                .and(path(format!(
                    "/proxy/network/integration/v1/sites/{MOCK_SITE_ID}/firewall/policies"
                )))
                .respond_with(ResponseTemplate::new(403))
                .with_priority(1)
                .mount(&server)
                .await;
        }
        mock_cmd(&server)
            .args(["traffic-lists", "refs", LIST, "-o", "json"])
            .assert()
            .failure()
            .stdout("");
    }
}

#[tokio::test]
async fn empty_references_are_scoped_to_firewall_policies() {
    let server = controller().await;
    mock_cmd(&server)
        .args(["firewall", "zones", "refs", ZONE])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "No references found in firewall policies",
        ));
    mock_cmd(&server)
        .args(["traffic-lists", "refs", LIST, "-o", "json"])
        .assert()
        .success()
        .stdout("[]\n");
}
