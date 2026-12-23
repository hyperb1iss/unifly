use crate::core_error::CoreError;
use crate::model::DnsPolicyType;

pub(in super::super) fn dns_policy_type_name(policy_type: DnsPolicyType) -> &'static str {
    policy_type.wire_name()
}

fn validation_failed(message: impl Into<String>) -> CoreError {
    CoreError::ValidationFailed {
        message: message.into(),
    }
}

fn dns_domain_value(
    domain: Option<&str>,
    domains: Option<&[String]>,
    fallback: Option<&str>,
) -> Option<String> {
    domain
        .map(str::to_owned)
        .or_else(|| domains.and_then(|values| values.first().cloned()))
        .or_else(|| {
            fallback
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        })
}

fn insert_string_field(
    fields: &mut serde_json::Map<String, serde_json::Value>,
    key: &str,
    value: Option<String>,
) {
    if let Some(value) = value {
        fields.insert(key.into(), serde_json::Value::String(value));
    }
}

fn insert_u16_field(
    fields: &mut serde_json::Map<String, serde_json::Value>,
    key: &str,
    value: Option<u16>,
) {
    if let Some(value) = value {
        fields.insert(
            key.into(),
            serde_json::Value::Number(serde_json::Number::from(value)),
        );
    }
}

fn insert_u32_field(
    fields: &mut serde_json::Map<String, serde_json::Value>,
    key: &str,
    value: Option<u32>,
) {
    if let Some(value) = value {
        fields.insert(
            key.into(),
            serde_json::Value::Number(serde_json::Number::from(value)),
        );
    }
}

fn ensure_dns_required_string(
    fields: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    policy_type: DnsPolicyType,
) -> Result<(), CoreError> {
    if fields
        .get(key)
        .and_then(serde_json::Value::as_str)
        .is_some()
    {
        Ok(())
    } else {
        Err(validation_failed(format!(
            "{policy_type} DNS policy requires `{key}`"
        )))
    }
}

fn ensure_dns_required_number(
    fields: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    policy_type: DnsPolicyType,
) -> Result<(), CoreError> {
    if fields
        .get(key)
        .and_then(serde_json::Value::as_u64)
        .is_some()
    {
        Ok(())
    } else {
        Err(validation_failed(format!(
            "{policy_type} DNS policy requires `{key}`"
        )))
    }
}

fn ensure_ttl(
    fields: &serde_json::Map<String, serde_json::Value>,
    policy_type: DnsPolicyType,
    most: u64,
) -> Result<(), CoreError> {
    ensure_dns_required_number(fields, "ttlSeconds", policy_type)?;
    let ttl = fields.get("ttlSeconds").and_then(serde_json::Value::as_u64);
    if ttl.is_some_and(|ttl| ttl > most) {
        return Err(validation_failed(format!(
            "the TTL of a {policy_type} record is at most {most} seconds"
        )));
    }
    Ok(())
}

fn validate_dns_policy_fields(
    policy_type: DnsPolicyType,
    fields: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), CoreError> {
    ensure_dns_required_string(fields, "domain", policy_type)?;

    match policy_type {
        DnsPolicyType::ARecord => {
            ensure_dns_required_string(fields, "ipv4Address", policy_type)?;
            ensure_ttl(fields, policy_type, 86_400)?;
        }
        DnsPolicyType::AaaaRecord => {
            ensure_dns_required_string(fields, "ipv6Address", policy_type)?;
            ensure_ttl(fields, policy_type, 86_400)?;
        }
        DnsPolicyType::CnameRecord => {
            ensure_dns_required_string(fields, "targetDomain", policy_type)?;
            ensure_ttl(fields, policy_type, 604_800)?;
        }
        DnsPolicyType::MxRecord => {
            ensure_dns_required_string(fields, "mailServerDomain", policy_type)?;
            ensure_dns_required_number(fields, "priority", policy_type)?;
        }
        DnsPolicyType::TxtRecord => {
            ensure_dns_required_string(fields, "text", policy_type)?;
        }
        DnsPolicyType::SrvRecord => {
            for key in ["serverDomain", "service", "protocol"] {
                ensure_dns_required_string(fields, key, policy_type)?;
            }
            for key in ["port", "priority", "weight"] {
                ensure_dns_required_number(fields, key, policy_type)?;
            }
        }
        DnsPolicyType::ForwardDomain => {
            ensure_dns_required_string(fields, "ipAddress", policy_type)?;
        }
    }

    Ok(())
}

pub(crate) fn build_create_dns_policy_fields(
    req: &crate::command::CreateDnsPolicyRequest,
) -> Result<serde_json::Map<String, serde_json::Value>, CoreError> {
    let mut fields = serde_json::Map::new();
    let domain = dns_domain_value(
        req.domain.as_deref(),
        req.domains.as_deref(),
        Some(req.name.as_str()),
    )
    .ok_or_else(|| validation_failed("DNS policy requires `domain`"))?;
    fields.insert("domain".into(), serde_json::Value::String(domain));

    match req.policy_type {
        DnsPolicyType::ARecord => {
            insert_string_field(
                &mut fields,
                "ipv4Address",
                req.ipv4_address.clone().or_else(|| req.value.clone()),
            );
            insert_u32_field(&mut fields, "ttlSeconds", req.ttl_seconds);
        }
        DnsPolicyType::AaaaRecord => {
            insert_string_field(
                &mut fields,
                "ipv6Address",
                req.ipv6_address.clone().or_else(|| req.value.clone()),
            );
            insert_u32_field(&mut fields, "ttlSeconds", req.ttl_seconds);
        }
        DnsPolicyType::CnameRecord => {
            insert_string_field(
                &mut fields,
                "targetDomain",
                req.target_domain.clone().or_else(|| req.value.clone()),
            );
            insert_u32_field(&mut fields, "ttlSeconds", req.ttl_seconds);
        }
        DnsPolicyType::MxRecord => {
            insert_string_field(
                &mut fields,
                "mailServerDomain",
                req.mail_server_domain.clone().or_else(|| req.value.clone()),
            );
            insert_u16_field(&mut fields, "priority", req.priority);
        }
        DnsPolicyType::TxtRecord => {
            insert_string_field(
                &mut fields,
                "text",
                req.text.clone().or_else(|| req.value.clone()),
            );
        }
        DnsPolicyType::SrvRecord => {
            insert_string_field(
                &mut fields,
                "serverDomain",
                req.server_domain.clone().or_else(|| req.value.clone()),
            );
            insert_string_field(&mut fields, "service", req.service.clone());
            insert_string_field(&mut fields, "protocol", req.protocol.clone());
            insert_u16_field(&mut fields, "port", req.port);
            insert_u16_field(&mut fields, "priority", req.priority);
            insert_u16_field(&mut fields, "weight", req.weight);
        }
        DnsPolicyType::ForwardDomain => {
            insert_string_field(
                &mut fields,
                "ipAddress",
                req.ip_address
                    .clone()
                    .or_else(|| req.upstream.clone())
                    .or_else(|| req.value.clone()),
            );
        }
    }

    validate_dns_policy_fields(req.policy_type, &fields)?;
    Ok(fields)
}

/// Refuses an update that names a field this record type does not have.
/// It would be dropped, and the update reported as made.
fn refuse_foreign_fields(
    policy_type: DnsPolicyType,
    update: &crate::command::UpdateDnsPolicyRequest,
) -> Result<(), CoreError> {
    use DnsPolicyType::{
        ARecord, AaaaRecord, CnameRecord, ForwardDomain, MxRecord, SrvRecord, TxtRecord,
    };

    let named: [(&str, bool, &[DnsPolicyType]); 15] = [
        // A record is known by its domain.
        ("name", update.name.is_some(), &[]),
        (
            "ttl_seconds",
            update.ttl_seconds.is_some(),
            &[ARecord, AaaaRecord, CnameRecord],
        ),
        (
            "priority",
            update.priority.is_some(),
            &[MxRecord, SrvRecord],
        ),
        ("ipv4_address", update.ipv4_address.is_some(), &[ARecord]),
        ("ipv6_address", update.ipv6_address.is_some(), &[AaaaRecord]),
        (
            "target_domain",
            update.target_domain.is_some(),
            &[CnameRecord],
        ),
        (
            "mail_server_domain",
            update.mail_server_domain.is_some(),
            &[MxRecord],
        ),
        ("text", update.text.is_some(), &[TxtRecord]),
        ("ip_address", update.ip_address.is_some(), &[ForwardDomain]),
        ("upstream", update.upstream.is_some(), &[ForwardDomain]),
        (
            "server_domain",
            update.server_domain.is_some(),
            &[SrvRecord],
        ),
        ("service", update.service.is_some(), &[SrvRecord]),
        ("protocol", update.protocol.is_some(), &[SrvRecord]),
        ("port", update.port.is_some(), &[SrvRecord]),
        ("weight", update.weight.is_some(), &[SrvRecord]),
    ];
    let foreign: Vec<&str> = named
        .iter()
        .filter(|(_, set, types)| *set && !types.contains(&policy_type))
        .map(|(field, ..)| *field)
        .collect();
    if foreign.is_empty() {
        return Ok(());
    }
    Err(validation_failed(format!(
        "DNS records of type {} have no {}",
        policy_type.wire_name(),
        foreign.join(", ")
    )))
}

pub(crate) fn build_update_dns_policy_fields(
    existing: &crate::integration_types::DnsPolicyResponse,
    update: &crate::command::UpdateDnsPolicyRequest,
) -> Result<serde_json::Map<String, serde_json::Value>, CoreError> {
    let policy_type = DnsPolicyType::from_wire(&existing.policy_type).ok_or_else(|| {
        validation_failed(format!(
            "cannot update DNS policy with unrecognized record type `{}`",
            existing.policy_type
        ))
    })?;
    refuse_foreign_fields(policy_type, update)?;
    let mut fields: serde_json::Map<String, serde_json::Value> =
        existing.extra.clone().into_iter().collect();

    if let Some(domain) = dns_domain_value(
        update.domain.as_deref(),
        update.domains.as_deref(),
        existing.domain.as_deref(),
    ) {
        fields.insert("domain".into(), serde_json::Value::String(domain));
    }

    match policy_type {
        DnsPolicyType::ARecord => {
            insert_string_field(
                &mut fields,
                "ipv4Address",
                update.ipv4_address.clone().or_else(|| update.value.clone()),
            );
            insert_u32_field(&mut fields, "ttlSeconds", update.ttl_seconds);
        }
        DnsPolicyType::AaaaRecord => {
            insert_string_field(
                &mut fields,
                "ipv6Address",
                update.ipv6_address.clone().or_else(|| update.value.clone()),
            );
            insert_u32_field(&mut fields, "ttlSeconds", update.ttl_seconds);
        }
        DnsPolicyType::CnameRecord => {
            insert_string_field(
                &mut fields,
                "targetDomain",
                update
                    .target_domain
                    .clone()
                    .or_else(|| update.value.clone()),
            );
            insert_u32_field(&mut fields, "ttlSeconds", update.ttl_seconds);
        }
        DnsPolicyType::MxRecord => {
            insert_string_field(
                &mut fields,
                "mailServerDomain",
                update
                    .mail_server_domain
                    .clone()
                    .or_else(|| update.value.clone()),
            );
            insert_u16_field(&mut fields, "priority", update.priority);
        }
        DnsPolicyType::TxtRecord => {
            insert_string_field(
                &mut fields,
                "text",
                update.text.clone().or_else(|| update.value.clone()),
            );
        }
        DnsPolicyType::SrvRecord => {
            insert_string_field(
                &mut fields,
                "serverDomain",
                update
                    .server_domain
                    .clone()
                    .or_else(|| update.value.clone()),
            );
            insert_string_field(&mut fields, "service", update.service.clone());
            insert_string_field(&mut fields, "protocol", update.protocol.clone());
            insert_u16_field(&mut fields, "port", update.port);
            insert_u16_field(&mut fields, "priority", update.priority);
            insert_u16_field(&mut fields, "weight", update.weight);
        }
        DnsPolicyType::ForwardDomain => {
            insert_string_field(
                &mut fields,
                "ipAddress",
                update
                    .ip_address
                    .clone()
                    .or_else(|| update.upstream.clone())
                    .or_else(|| update.value.clone()),
            );
        }
    }

    validate_dns_policy_fields(policy_type, &fields)?;
    Ok(fields)
}

#[cfg(test)]
mod tests {
    use super::{build_create_dns_policy_fields, dns_policy_type_name};
    use crate::command::CreateDnsPolicyRequest;
    use crate::model::DnsPolicyType;
    use serde_json::json;

    #[test]
    fn dns_policy_type_names_use_wire_record_tokens() {
        let cases = [
            (DnsPolicyType::ARecord, "A_RECORD"),
            (DnsPolicyType::AaaaRecord, "AAAA_RECORD"),
            (DnsPolicyType::CnameRecord, "CNAME_RECORD"),
            (DnsPolicyType::MxRecord, "MX_RECORD"),
            (DnsPolicyType::TxtRecord, "TXT_RECORD"),
            (DnsPolicyType::SrvRecord, "SRV_RECORD"),
            (DnsPolicyType::ForwardDomain, "FORWARD_DOMAIN"),
        ];
        for (policy_type, wire) in cases {
            assert_eq!(dns_policy_type_name(policy_type), wire);
            assert_eq!(
                DnsPolicyType::from_wire(wire),
                Some(policy_type),
                "round-trip for {wire}"
            );
        }
    }

    #[test]
    fn from_wire_accepts_every_serde_alias() {
        // The serde alias list on DnsPolicyType and from_wire are two lenient
        // input surfaces; every token one accepts, the other must too.
        let aliases = [
            ("A", DnsPolicyType::ARecord),
            ("AAAA", DnsPolicyType::AaaaRecord),
            ("CNAME", DnsPolicyType::CnameRecord),
            ("MX", DnsPolicyType::MxRecord),
            ("TXT", DnsPolicyType::TxtRecord),
            ("SRV", DnsPolicyType::SrvRecord),
            ("FORWARD", DnsPolicyType::ForwardDomain),
            ("Forward", DnsPolicyType::ForwardDomain),
        ];
        for (token, expected) in aliases {
            assert_eq!(
                DnsPolicyType::from_wire(token),
                Some(expected),
                "from_wire must accept `{token}`"
            );
            let parsed: DnsPolicyType = serde_json::from_value(json!(token))
                .unwrap_or_else(|_| panic!("serde must accept `{token}`"));
            assert_eq!(parsed, expected, "serde alias for `{token}`");
        }
    }

    #[test]
    fn a_ttl_is_held_to_the_limit_of_its_record_type() {
        let create = |policy_type: &str, value: &str, ttl: u32| {
            build_create_dns_policy_fields(
                &serde_json::from_value(json!({
                    "name": "nas.example.net", "policy_type": policy_type, "enabled": true,
                    "domain": "nas.example.net", "value": value, "ttl_seconds": ttl,
                }))
                .expect("a request"),
            )
        };
        assert!(create("CNAME", "files.example.net", 604_800).is_ok());
        assert!(create("CNAME", "files.example.net", 604_801).is_err());
        assert!(create("A", "10.0.1.9", 86_400).is_ok());
        let refused = create("A", "10.0.1.9", 172_800).expect_err("too long for an A record");
        assert!(refused.to_string().contains("86400"), "{refused}");
    }

    #[test]
    fn dns_create_fields_use_type_specific_schema_keys() {
        let fields = build_create_dns_policy_fields(&CreateDnsPolicyRequest {
            name: "example.com".into(),
            policy_type: DnsPolicyType::ARecord,
            enabled: true,
            domain: Some("example.com".into()),
            domains: None,
            upstream: None,
            value: Some("192.168.1.10".into()),
            ttl_seconds: Some(600),
            priority: None,
            ipv4_address: None,
            ipv6_address: None,
            target_domain: None,
            mail_server_domain: None,
            text: None,
            ip_address: None,
            server_domain: None,
            service: None,
            protocol: None,
            port: None,
            weight: None,
        })
        .expect("valid DNS fields");

        assert_eq!(fields.get("domain"), Some(&json!("example.com")));
        assert_eq!(fields.get("ipv4Address"), Some(&json!("192.168.1.10")));
        assert_eq!(fields.get("ttlSeconds"), Some(&json!(600)));
        assert!(fields.get("value").is_none());
        assert!(fields.get("ttl").is_none());
    }
}
