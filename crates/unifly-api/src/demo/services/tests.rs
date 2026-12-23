use crate::command::{Command, CommandResult, CreateDnsPolicyRequest, UpdateDnsPolicyRequest};
use crate::demo::DEFAULT_DEMO_SEED;
use crate::demo::fleet::Fleet;
use crate::demo::sim::Simulation;
use crate::demo::tests::anchor as now;
use crate::model::{DnsPolicy, DnsPolicyType};

fn sim() -> Simulation {
    Simulation::new(Fleet::generate(DEFAULT_DEMO_SEED, now()))
}

fn records(sim: &Simulation) -> Vec<DnsPolicy> {
    sim.refresh_snapshot().dns.expect("DNS records")
}

fn create(sim: &mut Simulation, fields: serde_json::Value) -> Result<DnsPolicy, String> {
    let request: CreateDnsPolicyRequest = serde_json::from_value(fields).expect("request");
    let (result, delta) = sim
        .apply_command(Command::CreateDnsPolicy(request), now())
        .map_err(|error| error.to_string())?;
    assert!(delta.config_changed);
    match result {
        CommandResult::DnsPolicy(record) => Ok(record),
        other => panic!("a created record comes back, not {other:?}"),
    }
}

#[test]
fn every_record_type_is_on_show_and_one_record_is_off() {
    let records = records(&sim());
    for policy_type in [
        DnsPolicyType::ARecord,
        DnsPolicyType::AaaaRecord,
        DnsPolicyType::CnameRecord,
        DnsPolicyType::MxRecord,
        DnsPolicyType::TxtRecord,
        DnsPolicyType::SrvRecord,
        DnsPolicyType::ForwardDomain,
    ] {
        assert!(
            records
                .iter()
                .any(|record| record.policy_type == policy_type),
            "no {policy_type} record"
        );
    }
    assert_eq!(records.iter().filter(|record| !record.enabled).count(), 1);
    assert!(records.iter().all(|record| !record.value.is_empty()));
}

#[test]
fn a_record_is_created_switched_off_and_deleted() {
    let mut sim = sim();
    let before = records(&sim).len();
    let fields = serde_json::json!({
        "name": "wiki.neonharbor.example", "policy_type": "ARecord", "enabled": true,
        "value": "10.40.20.60", "ttl_seconds": 300,
    });
    let created = create(&mut sim, fields.clone()).expect("create");
    assert_eq!(created.value, "10.40.20.60");
    let twice = create(&mut sim, fields).expect_err("the same record twice");
    assert!(twice.contains("already has this record"), "{twice}");

    let update = UpdateDnsPolicyRequest {
        enabled: Some(false),
        ..UpdateDnsPolicyRequest::default()
    };
    let id = created.id.clone();
    sim.apply_command(
        Command::UpdateDnsPolicy {
            id: id.clone(),
            update,
        },
        now(),
    )
    .expect("switch off");
    let held = records(&sim)
        .into_iter()
        .find(|record| record.id == id)
        .expect("still listed");
    assert!(!held.enabled);
    assert_eq!(
        (held.value.as_str(), held.ttl_seconds),
        ("10.40.20.60", Some(300))
    );

    sim.apply_command(Command::DeleteDnsPolicy { id }, now())
        .expect("delete");
    assert_eq!(records(&sim).len(), before);
}
