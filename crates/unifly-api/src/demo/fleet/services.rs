// ── Demo services: local DNS records ──

use serde_json::{Map, Value, json};

use super::{Fleet, uuid_from};
use crate::demo::catalog::WAN_IP;
use crate::demo::rng::DemoRng;
use crate::integration_types::DnsPolicyResponse;

pub(super) fn build(fleet: &mut Fleet, rng: &mut DemoRng) {
    fleet.dns = dns_records(rng);
}

/// A local DNS record as the Integration API returns it.
pub(crate) fn dns_record(
    rng: &mut DemoRng,
    policy_type: &str,
    enabled: bool,
    fields: Map<String, Value>,
) -> DnsPolicyResponse {
    let mut fields = fields;
    let domain = match fields.remove("domain") {
        Some(Value::String(domain)) => Some(domain),
        _ => None,
    };
    DnsPolicyResponse {
        id: uuid_from(rng),
        policy_type: policy_type.into(),
        enabled,
        domain,
        metadata: json!({ "origin": "USER_DEFINED" }),
        extra: fields.into_iter().collect(),
    }
}

fn dns_records(rng: &mut DemoRng) -> Vec<DnsPolicyResponse> {
    let host = |name: &str| format!("{name}.neonharbor.example");
    let a = |name: &str, address: &str| {
        (
            "A_RECORD",
            json!({ "domain": host(name), "ipv4Address": address, "ttlSeconds": 300 }),
        )
    };
    let alias = |name: &str, target: &str| {
        (
            "CNAME_RECORD",
            json!({ "domain": host(name), "targetDomain": host(target), "ttlSeconds": 3_600 }),
        )
    };
    let staging = host("staging");
    [
        a("nas", "10.40.20.5"),
        a("dailies", "10.40.20.40"),
        a("license", "10.40.20.41"),
        a("printer", "10.40.40.30"),
        a("lighting", "10.40.40.52"),
        // Points at a render node nobody has racked yet.
        a("staging", "10.40.20.45"),
        (
            "AAAA_RECORD",
            json!({
                "domain": host("color"), "ipv6Address": "2001:db8:4e48:10::21",
                "ttlSeconds": 300,
            }),
        ),
        alias("review", "dailies"),
        alias("assets", "nas"),
        (
            "MX_RECORD",
            json!({
                "domain": "neonharbor.example", "mailServerDomain": host("mail"),
                "priority": 10,
            }),
        ),
        (
            "TXT_RECORD",
            json!({
                "domain": "neonharbor.example",
                "text": format!("v=spf1 ip4:{WAN_IP} -all"),
            }),
        ),
        (
            "SRV_RECORD",
            json!({
                "domain": "neonharbor.example", "serverDomain": host("directory"),
                "service": "_ldap", "protocol": "_tcp", "port": 389, "priority": 10,
                "weight": 5,
            }),
        ),
        (
            "FORWARD_DOMAIN",
            json!({ "domain": "cloudrender.example", "ipAddress": "198.51.100.53" }),
        ),
    ]
    .into_iter()
    .map(|(policy_type, fields)| {
        let fields = fields.as_object().cloned().unwrap_or_default();
        let enabled = fields.get("domain") != Some(&json!(staging));
        dns_record(rng, policy_type, enabled, fields)
    })
    .collect()
}
