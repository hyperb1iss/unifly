mod admin;
mod backups;
pub(crate) mod common;
mod content_filtering;
pub(crate) mod policies;
mod port_forwards;
mod raw;
pub(crate) mod routing;
mod settings;
mod stats;
pub(crate) mod switching;
mod system;
pub(crate) mod unredacted;
pub(crate) mod vpn;
mod wifi;

#[cfg(feature = "demo")]
pub(crate) use vpn::inventory_from_raw as vpn_inventory_from_raw;

#[cfg(test)]
mod concurrency;
