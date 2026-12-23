// ── Demo writes to the network's services ──
//
// Local DNS records can be created, edited, and deleted. A write goes
// through the same field builders a controller's does, so what a request
// has to carry is checked the same way.

use jiff::Timestamp;

use super::commands::{command_name, unavailable};
use super::config::{not_found, rejected};
use super::fleet::services::dns_record;
use super::sim::{Delta, Simulation};
use crate::command::{Command, CommandResult, CreateDnsPolicyRequest, UpdateDnsPolicyRequest};
use crate::controller::dns_fields::{
    build_create_dns_policy_fields, build_update_dns_policy_fields,
};
use crate::convert::dns_policy_from_integration;
use crate::core_error::CoreError;
use crate::integration_types::DnsPolicyResponse;
use crate::model::EntityId;

const DNS_CHANGED: &str = "EVT_AD_DnsRecordChanged";

fn record_name(record: &DnsPolicyResponse) -> &str {
    record.domain.as_deref().unwrap_or("unnamed")
}

impl Simulation {
    /// Apply a command to one of the network's services, or refuse one
    /// the demo does not simulate.
    pub(super) fn apply_service_command(
        &mut self,
        command: Command,
        now: Timestamp,
        delta: &mut Delta,
    ) -> Result<CommandResult, CoreError> {
        match command {
            Command::CreateDnsPolicy(request) => {
                return self.create_dns_record(&request, now, delta);
            }
            Command::UpdateDnsPolicy { id, update } => {
                self.update_dns_record(&id, &update, now, delta)?;
            }
            Command::DeleteDnsPolicy { id } => self.delete_dns_record(&id, now, delta)?,
            Command::RestartVpnClientConnection { id } => self.restart_vpn_connection(&id)?,
            Command::CreateVouchers(request) => return self.create_vouchers(&request, now, delta),
            Command::DeleteVoucher { id } => self.delete_voucher(&id, now, delta)?,
            other => return Err(unavailable(&command_name(&other))),
        }
        Ok(CommandResult::Ok)
    }

    fn dns_record_index(&self, id: &EntityId) -> Result<usize, CoreError> {
        self.fleet
            .dns
            .iter()
            .position(|record| EntityId::Uuid(record.id) == *id)
            .ok_or_else(|| not_found("DNS record", id))
    }

    fn create_dns_record(
        &mut self,
        request: &CreateDnsPolicyRequest,
        now: Timestamp,
        delta: &mut Delta,
    ) -> Result<CommandResult, CoreError> {
        let fields = build_create_dns_policy_fields(request)?;
        let policy_type = request.policy_type.wire_name();
        let record = dns_record(&mut self.rng, policy_type, request.enabled, fields);
        let taken = self.fleet.dns.iter().any(|other| {
            other.policy_type == record.policy_type
                && other.domain == record.domain
                && other.extra == record.extra
        });
        if taken {
            return Err(rejected(format!(
                "{} already has this record",
                record_name(&record)
            )));
        }
        let message = format!("DNS record \"{}\" was created", record_name(&record));
        self.fleet.dns.push(record.clone());
        self.admin_event(now, DNS_CHANGED, message, delta);
        Ok(dns_policy_from_integration(record).map_or(CommandResult::Ok, CommandResult::DnsPolicy))
    }

    fn update_dns_record(
        &mut self,
        id: &EntityId,
        update: &UpdateDnsPolicyRequest,
        now: Timestamp,
        delta: &mut Delta,
    ) -> Result<(), CoreError> {
        let index = self.dns_record_index(id)?;
        let record = &mut self.fleet.dns[index];
        let mut fields = build_update_dns_policy_fields(record, update)?;
        if let Some(serde_json::Value::String(domain)) = fields.remove("domain") {
            record.domain = Some(domain);
        }
        record.extra = fields.into_iter().collect();
        record.enabled = update.enabled.unwrap_or(record.enabled);
        let message = format!("DNS record \"{}\" was updated", record_name(record));
        self.admin_event(now, DNS_CHANGED, message, delta);
        Ok(())
    }

    fn delete_dns_record(
        &mut self,
        id: &EntityId,
        now: Timestamp,
        delta: &mut Delta,
    ) -> Result<(), CoreError> {
        let index = self.dns_record_index(id)?;
        let removed = self.fleet.dns.remove(index);
        let message = format!("DNS record \"{}\" was deleted", record_name(&removed));
        self.admin_event(now, DNS_CHANGED, message, delta);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
