// ── Demo writes to the hotspot vouchers ──

use jiff::Timestamp;

use super::config::{not_found, rejected};
use super::fleet::vouchers::unused;
use super::sim::{Delta, Simulation};
use crate::command::{CommandResult, CreateVouchersRequest};
use crate::core_error::CoreError;
use crate::model::{EntityId, Voucher};

/// Refuse what the controller's own limits refuse.
fn check(request: &CreateVouchersRequest) -> Result<(), CoreError> {
    let within = |value: Option<u64>, low: u64, high: u64, what: &str| match value {
        Some(value) if !(low..=high).contains(&value) => {
            Err(rejected(format!("{what} must be from {low} to {high}")))
        }
        _ => Ok(()),
    };
    within(Some(request.count.into()), 1, 1_000, "The count")?;
    within(
        request.time_limit_minutes.map(u64::from),
        1,
        1_000_000,
        "The time limit in minutes",
    )?;
    within(
        request.data_usage_limit_mb,
        1,
        1_048_576,
        "The data limit in megabytes",
    )?;
    within(
        request.authorized_guest_limit.map(u64::from),
        1,
        u64::MAX,
        "The guest limit",
    )?;
    for rate in [request.rx_rate_limit_kbps, request.tx_rate_limit_kbps] {
        within(rate, 2, 100_000, "A speed limit in kbps")?;
    }
    if request.name.as_ref().is_some_and(String::is_empty) {
        return Err(rejected("The note must not be empty"));
    }
    Ok(())
}

impl Simulation {
    pub(super) fn create_vouchers(
        &mut self,
        request: &CreateVouchersRequest,
        now: Timestamp,
        delta: &mut Delta,
    ) -> Result<CommandResult, CoreError> {
        check(request)?;
        let created: Vec<Voucher> = (0..request.count)
            .map(|_| unused(&mut self.rng, request, now))
            .collect();
        self.fleet.vouchers.extend(created.iter().cloned());
        let message = match request.count {
            1 => "1 hotspot voucher was created".to_owned(),
            count => format!("{count} hotspot vouchers were created"),
        };
        self.admin_event(now, "EVT_AD_VoucherCreated", message, delta);
        Ok(CommandResult::Vouchers(created))
    }

    pub(super) fn delete_voucher(
        &mut self,
        id: &EntityId,
        now: Timestamp,
        delta: &mut Delta,
    ) -> Result<(), CoreError> {
        let index = self
            .fleet
            .vouchers
            .iter()
            .position(|voucher| voucher.id == *id)
            .ok_or_else(|| not_found("voucher", id))?;
        self.fleet.vouchers.remove(index);
        // The code is as good as a key, so the event does not repeat it.
        let message = "A hotspot voucher was deleted".to_owned();
        self.admin_event(now, "EVT_AD_VoucherDeleted", message, delta);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::command::Command;
    use crate::demo::DEFAULT_DEMO_SEED;
    use crate::demo::fleet::Fleet;
    use crate::demo::tests::anchor as now;

    fn sim() -> Simulation {
        Simulation::new(Fleet::generate(DEFAULT_DEMO_SEED, now()))
    }

    fn vouchers(sim: &Simulation) -> Vec<Voucher> {
        sim.refresh_snapshot().vouchers.expect("vouchers")
    }

    fn request(count: u32) -> CreateVouchersRequest {
        CreateVouchersRequest {
            count,
            name: Some("Press".into()),
            time_limit_minutes: Some(90),
            data_usage_limit_mb: Some(500),
            rx_rate_limit_kbps: None,
            tx_rate_limit_kbps: None,
            authorized_guest_limit: Some(2),
        }
    }

    #[test]
    fn the_guests_online_came_in_on_the_vouchers_in_use() {
        let sim = sim();
        let guests = sim
            .refresh_snapshot()
            .clients
            .iter()
            .filter(|client| {
                client
                    .guest_auth
                    .as_ref()
                    .is_some_and(|auth| auth.authorized)
            })
            .count();
        let vouchers = vouchers(&sim);
        let in_use = vouchers
            .iter()
            .filter(|voucher| voucher.activated_at.is_some() && !voucher.expired);
        let admitted: u32 = in_use
            .filter_map(|voucher| voucher.authorized_guest_count)
            .sum();
        assert_eq!(usize::try_from(admitted), Ok(guests));
        assert!(vouchers.iter().any(|voucher| voucher.expired));
        assert!(vouchers.iter().any(|v| v.activated_at.is_none()));

        let codes: HashSet<&str> = vouchers.iter().map(|v| v.code.as_str()).collect();
        assert_eq!(codes.len(), vouchers.len());
        assert!(codes.iter().all(|code| code.len() == 10));
    }

    #[test]
    fn vouchers_are_created_as_asked_and_deleted_one_at_a_time() {
        let mut sim = sim();
        let before = vouchers(&sim).len();
        let (result, delta) = sim
            .apply_command(Command::CreateVouchers(request(3)), now())
            .expect("create");
        assert!(delta.config_changed);
        let CommandResult::Vouchers(created) = result else {
            panic!("the new vouchers come back, not {result:?}");
        };
        assert_eq!(created.len(), 3);
        assert_eq!(vouchers(&sim).len(), before + 3);
        assert_eq!(created[0].authorized_guest_count, Some(0));
        assert_eq!(created[0].time_limit_minutes, Some(90));
        assert!(!delta.events[0].message.contains(&created[0].code));

        let delete = Command::DeleteVoucher {
            id: created[1].id.clone(),
        };
        sim.apply_command(delete.clone(), now()).expect("delete");
        assert!(!vouchers(&sim).iter().any(|v| v.id == created[1].id));
        assert!(sim.apply_command(delete, now()).is_err());
    }

    #[test]
    fn a_request_past_the_controllers_limits_is_refused() {
        let mut sim = sim();
        let mut refuse = |request: CreateVouchersRequest| {
            let command = Command::CreateVouchers(request);
            sim.apply_command(command, now())
                .expect_err("refused")
                .to_string()
        };
        assert!(refuse(request(0)).contains("from 1 to 1000"));
        assert!(refuse(request(1_001)).contains("from 1 to 1000"));
        let slow = CreateVouchersRequest {
            tx_rate_limit_kbps: Some(1),
            ..request(1)
        };
        assert!(refuse(slow).contains("from 2 to 100000"));
    }
}
