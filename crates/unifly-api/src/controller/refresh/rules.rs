//! Targeted post-write reads share the refresh gate with background reads
//! so a previous snapshot cannot overwrite a verified rule.

use std::sync::Arc;

use super::{Controller, CoreError};

macro_rules! refresh_rules {
    ($refresh:ident, $fetch:ident, $sync:ident) => {
        /// Replace this collection only on a complete read. On failure,
        /// keep the last known rows and propagate the error to the caller.
        pub async fn $refresh(&self) -> Result<(), CoreError> {
            let _gate = self.inner.refresh_gate.lock().await;
            match self.$fetch().await {
                Ok(rows) => {
                    self.store()
                        .$sync(Some(rows.into_iter().map(Arc::unwrap_or_clone).collect()));
                    Ok(())
                }
                Err(error) => {
                    self.store().$sync(None);
                    Err(error)
                }
            }
        }
    };
}

impl Controller {
    refresh_rules!(
        refresh_firewall_policies,
        fetch_firewall_policies,
        sync_policies
    );
    refresh_rules!(refresh_acl_rules, fetch_acl_rules, sync_acls);
    refresh_rules!(refresh_nat_policies, fetch_nat_policies, sync_nat);
    refresh_rules!(refresh_dns_policies, fetch_dns_policies, sync_dns);
    refresh_rules!(refresh_vouchers, fetch_vouchers, sync_vouchers);
}
