//! The form for a new DNS record. The type decides which fields there are
//! and what the value has to look like; everything the controller would
//! refuse is caught here, on the field to fix.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;

use unifly_api::CreateDnsPolicyRequest;
use unifly_api::model::{DnsPolicy, DnsPolicyType};

use super::super::form::{Draft, ServiceForm};
use super::super::state::format_lease_time;
use super::{answer, owner_name};

/// Longest name the controller takes.
const MAX_NAME: usize = 127;
/// Longest text a TXT record takes.
const MAX_TEXT: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DnsField {
    Type,
    Name,
    Value,
    Ttl,
    Service,
    Protocol,
    Port,
    Priority,
    Weight,
}

/// The types in the order the form steps through them: the common ones
/// first.
const TYPES: [DnsPolicyType; 7] = [
    DnsPolicyType::ARecord,
    DnsPolicyType::AaaaRecord,
    DnsPolicyType::CnameRecord,
    DnsPolicyType::MxRecord,
    DnsPolicyType::TxtRecord,
    DnsPolicyType::SrvRecord,
    DnsPolicyType::ForwardDomain,
];

pub(crate) struct DnsForm {
    policy_type: DnsPolicyType,
    pub(crate) draft: Draft<DnsField>,
}

/// Why a field cannot be sent as it is.
type Invalid = (DnsField, String);

fn invalid<T>(field: DnsField, message: impl Into<String>) -> Result<T, Invalid> {
    Err((field, message.into()))
}

impl DnsForm {
    pub(crate) fn new() -> Self {
        Self {
            policy_type: DnsPolicyType::ARecord,
            draft: Draft::new([
                (DnsField::Name, ""),
                (DnsField::Value, ""),
                (DnsField::Ttl, "3600"),
                (DnsField::Service, ""),
                (DnsField::Protocol, "_tcp"),
                (DnsField::Port, ""),
                (DnsField::Priority, "10"),
                (DnsField::Weight, "0"),
            ]),
        }
    }

    /// Check the draft and build the request, or keep it open with the
    /// reason. `existing` is what the site already answers with.
    pub(super) fn submit(&mut self, existing: &[Arc<DnsPolicy>]) -> Option<CreateDnsPolicyRequest> {
        match self.request(existing) {
            Ok(request) => {
                self.draft.clear_problem();
                Some(request)
            }
            Err((field, message)) => {
                self.reject(field, message);
                None
            }
        }
    }

    fn request(&self, existing: &[Arc<DnsPolicy>]) -> Result<CreateDnsPolicyRequest, Invalid> {
        let kind = self.policy_type;
        let name = self.host(DnsField::Name)?;
        let value = self.value(&name)?;
        let has = |field| self.fields().contains(&field);
        let number = |field| has(field).then(|| self.number(field)).transpose();
        let label = |field| has(field).then(|| self.label_part(field)).transpose();
        let request = CreateDnsPolicyRequest {
            name: name.clone(),
            policy_type: kind,
            enabled: true,
            domain: Some(name),
            domains: None,
            upstream: None,
            value: Some(value.clone()),
            ttl_seconds: has(DnsField::Ttl).then(|| self.ttl()).transpose()?,
            priority: number(DnsField::Priority)?,
            ipv4_address: None,
            ipv6_address: None,
            target_domain: None,
            mail_server_domain: None,
            text: None,
            ip_address: None,
            server_domain: None,
            service: label(DnsField::Service)?,
            protocol: label(DnsField::Protocol)?,
            port: number(DnsField::Port)?,
            weight: number(DnsField::Weight)?,
        };
        let taken = existing.iter().find(|record| {
            record.policy_type == kind
                && Some(&record.domain) == request.domain.as_ref()
                && record.server_domain.as_ref().unwrap_or(&record.value) == &value
                && record.service == request.service
                && record.protocol == request.protocol
                && record.port == request.port
        });
        if let Some(record) = taken {
            return invalid(
                DnsField::Name,
                format!(
                    "{} already answers with {}",
                    owner_name(record),
                    answer(record)
                ),
            );
        }
        Ok(request)
    }

    /// A name the gateway can answer for, or send lookups to.
    fn host(&self, field: DnsField) -> Result<String, Invalid> {
        let name = self.draft.text(field).trim_end_matches('.');
        let what = if field == DnsField::Name {
            "name"
        } else {
            "host name"
        };
        if name.is_empty() {
            return invalid(field, format!("Enter a {what}, such as nas.example.lan"));
        }
        if name.chars().count() > MAX_NAME {
            return invalid(field, format!("At most {MAX_NAME} characters"));
        }
        if name.parse::<IpAddr>().is_ok() {
            return invalid(field, format!("This is an address; it needs a {what}"));
        }
        let well_formed = name.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= 63
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '*'))
        });
        if !well_formed {
            return invalid(
                field,
                "Use letters, digits, and hyphens, with a dot between parts",
            );
        }
        Ok(name.to_ascii_lowercase())
    }

    fn value(&self, name: &str) -> Result<String, Invalid> {
        let at = DnsField::Value;
        let text = self.draft.text(at);
        match self.policy_type {
            DnsPolicyType::ARecord => match text.parse::<Ipv4Addr>() {
                Ok(address) => Ok(address.to_string()),
                Err(_) if text.parse::<Ipv6Addr>().is_ok() => {
                    invalid(at, "This is an IPv6 address, which takes an AAAA record")
                }
                Err(_) => invalid(at, "Enter an IPv4 address, such as 10.0.10.5"),
            },
            DnsPolicyType::AaaaRecord => match text.parse::<Ipv6Addr>() {
                Ok(address) => Ok(address.to_string()),
                Err(_) if text.parse::<Ipv4Addr>().is_ok() => {
                    invalid(at, "This is an IPv4 address, which takes an A record")
                }
                Err(_) => invalid(at, "Enter an IPv6 address, such as 2001:db8::5"),
            },
            DnsPolicyType::ForwardDomain => match text.parse::<IpAddr>() {
                Ok(address) => Ok(address.to_string()),
                Err(_) => invalid(at, "Enter the DNS server's address"),
            },
            DnsPolicyType::TxtRecord if text.is_empty() => {
                invalid(at, "Enter the text it answers with")
            }
            DnsPolicyType::TxtRecord if text.chars().count() > MAX_TEXT => {
                invalid(at, format!("At most {MAX_TEXT} characters"))
            }
            // The gateway reads a comma outside quotes as a separator.
            DnsPolicyType::TxtRecord
                if text.contains(',') && !(text.starts_with('"') && text.ends_with('"')) =>
            {
                invalid(at, "Text with a comma has to be in double quotes")
            }
            DnsPolicyType::TxtRecord => Ok(text.to_owned()),
            DnsPolicyType::CnameRecord | DnsPolicyType::MxRecord | DnsPolicyType::SrvRecord => {
                let target = self.host(at)?;
                if self.policy_type == DnsPolicyType::CnameRecord && target == name {
                    return invalid(at, "An alias cannot point at itself");
                }
                Ok(target)
            }
        }
    }

    /// The longest TTL the controller takes for this type: a day, or a
    /// week for an alias.
    fn max_ttl(&self) -> u32 {
        if self.policy_type == DnsPolicyType::CnameRecord {
            604_800
        } else {
            86_400
        }
    }

    fn ttl(&self) -> Result<u32, Invalid> {
        let max = self.max_ttl();
        self.draft
            .text(DnsField::Ttl)
            .parse()
            .ok()
            .filter(|ttl| *ttl <= max)
            .map_or_else(
                || invalid(DnsField::Ttl, format!("Enter seconds, from 0 to {max}")),
                Ok,
            )
    }

    fn number(&self, field: DnsField) -> Result<u16, Invalid> {
        self.draft
            .text(field)
            .parse()
            .map_or_else(|_| invalid(field, "Enter a number from 0 to 65535"), Ok)
    }

    /// The `_ldap` or `_tcp` part of an SRV name. The underscore is the
    /// convention, not something to make anyone type.
    fn label_part(&self, field: DnsField) -> Result<String, Invalid> {
        let bare = self.draft.text(field).trim_start_matches('_');
        let well_formed = !bare.is_empty()
            && bare
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-');
        if well_formed {
            return Ok(format!("_{}", bare.to_ascii_lowercase()));
        }
        let example = if field == DnsField::Service {
            "Enter the service, such as _ldap"
        } else {
            "Enter the transport, such as _tcp or _udp"
        };
        invalid(field, example)
    }
}

impl ServiceForm for DnsForm {
    type Field = DnsField;

    fn draft(&self) -> &Draft<DnsField> {
        &self.draft
    }

    fn draft_mut(&mut self) -> &mut Draft<DnsField> {
        &mut self.draft
    }

    fn heading(&self) -> &'static str {
        " New DNS record "
    }

    fn fields(&self) -> &'static [DnsField] {
        use DnsField::{Name, Port, Priority, Protocol, Service, Ttl, Type, Value, Weight};
        match self.policy_type {
            DnsPolicyType::ARecord | DnsPolicyType::AaaaRecord | DnsPolicyType::CnameRecord => {
                &[Type, Name, Value, Ttl]
            }
            DnsPolicyType::MxRecord => &[Type, Name, Value, Priority],
            DnsPolicyType::TxtRecord | DnsPolicyType::ForwardDomain => &[Type, Name, Value],
            DnsPolicyType::SrvRecord => {
                &[Type, Service, Protocol, Name, Value, Port, Priority, Weight]
            }
        }
    }

    fn label(&self, field: DnsField) -> &'static str {
        match (field, self.policy_type) {
            (DnsField::Type, _) => "Type",
            (
                DnsField::Name,
                DnsPolicyType::MxRecord | DnsPolicyType::SrvRecord | DnsPolicyType::ForwardDomain,
            ) => "Domain",
            (DnsField::Name, _) => "Name",
            (DnsField::Value, DnsPolicyType::ARecord | DnsPolicyType::AaaaRecord) => "Address",
            (DnsField::Value, DnsPolicyType::CnameRecord) => "Points to",
            (DnsField::Value, DnsPolicyType::MxRecord) => "Mail server",
            (DnsField::Value, DnsPolicyType::TxtRecord) => "Text",
            (DnsField::Value, DnsPolicyType::SrvRecord) => "Server",
            (DnsField::Value, DnsPolicyType::ForwardDomain) => "DNS server",
            (DnsField::Ttl, _) => "TTL",
            (DnsField::Service, _) => "Service",
            (DnsField::Protocol, _) => "Transport",
            (DnsField::Port, _) => "Port",
            (DnsField::Priority, _) => "Priority",
            (DnsField::Weight, _) => "Weight",
        }
    }

    fn placeholder(&self, field: DnsField) -> &'static str {
        match (field, self.policy_type) {
            (
                DnsField::Name,
                DnsPolicyType::MxRecord | DnsPolicyType::SrvRecord | DnsPolicyType::ForwardDomain,
            ) => "example.lan",
            (DnsField::Name, _) => "nas.example.lan",
            (DnsField::Value, DnsPolicyType::ARecord) => "IPv4 address",
            (DnsField::Value, DnsPolicyType::AaaaRecord) => "IPv6 address",
            (DnsField::Value, DnsPolicyType::ForwardDomain) => "IPv4 or IPv6 address",
            (DnsField::Value, DnsPolicyType::TxtRecord) => "",
            (DnsField::Value, _) => "host name",
            (DnsField::Ttl, _) => "seconds",
            (DnsField::Service, _) => "_ldap",
            (DnsField::Protocol, _) => "_tcp",
            _ => "0 to 65535",
        }
    }

    fn accepts(field: DnsField, ch: char) -> bool {
        match field {
            DnsField::Type => false,
            DnsField::Value => true,
            DnsField::Ttl | DnsField::Port | DnsField::Priority | DnsField::Weight => {
                ch.is_ascii_digit()
            }
            DnsField::Name | DnsField::Service | DnsField::Protocol => !ch.is_whitespace(),
        }
    }

    fn note(&self, field: DnsField) -> Option<String> {
        match field {
            DnsField::Type => Some(
                match self.policy_type {
                    DnsPolicyType::ARecord => "a name's IPv4 address",
                    DnsPolicyType::AaaaRecord => "a name's IPv6 address",
                    DnsPolicyType::CnameRecord => "an alias of another name",
                    DnsPolicyType::MxRecord => "where a domain takes mail",
                    DnsPolicyType::TxtRecord => "text a name answers with",
                    DnsPolicyType::SrvRecord => "where a service runs",
                    DnsPolicyType::ForwardDomain => "ask another server for a domain",
                }
                .to_owned(),
            ),
            DnsField::Ttl => self
                .ttl()
                .ok()
                .filter(|ttl| *ttl >= 60)
                .map(|ttl| format!("= {}", format_lease_time(ttl.into()))),
            _ => None,
        }
    }

    fn choice(&self, field: DnsField) -> Option<&'static str> {
        (field == DnsField::Type).then_some(match self.policy_type {
            DnsPolicyType::ARecord => "A",
            DnsPolicyType::AaaaRecord => "AAAA",
            DnsPolicyType::CnameRecord => "CNAME",
            DnsPolicyType::MxRecord => "MX",
            DnsPolicyType::TxtRecord => "TXT",
            DnsPolicyType::SrvRecord => "SRV",
            DnsPolicyType::ForwardDomain => "Forward",
        })
    }

    fn step_choice(&mut self, delta: isize) {
        let at = TYPES
            .iter()
            .position(|kind| *kind == self.policy_type)
            .unwrap_or(0);
        let len = TYPES.len();
        let step = delta.rem_euclid(isize::try_from(len).unwrap_or(1));
        self.policy_type = TYPES[at.saturating_add_signed(step) % len];
        self.draft.clear_problem();
    }
}
