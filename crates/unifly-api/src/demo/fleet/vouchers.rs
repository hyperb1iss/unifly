// ── Demo hotspot vouchers ──
//
// The guests in the client list came in on a voucher, so the vouchers in
// use add up to them and run out when their access does.

use jiff::{SignedDuration, Timestamp};

use super::{Fleet, uuid_from};
use crate::command::CreateVouchersRequest;
use crate::demo::rng::DemoRng;
use crate::model::common::DataSource;
use crate::model::{EntityId, Voucher};

const HOUR: u32 = 60;
const DAY: u32 = 24 * HOUR;

/// A voucher as the controller makes one: nobody has used it, and its time
/// starts with the first guest.
pub(crate) fn unused(
    rng: &mut DemoRng,
    request: &CreateVouchersRequest,
    created_at: Timestamp,
) -> Voucher {
    Voucher {
        id: EntityId::Uuid(uuid_from(rng)),
        code: format!("{:05}{:05}", rng.range(0, 99_999), rng.range(0, 99_999)),
        name: Some(request.name.clone().unwrap_or_else(|| "Voucher".into())),
        created_at: Some(created_at),
        activated_at: None,
        expires_at: None,
        expired: false,
        time_limit_minutes: Some(request.time_limit_minutes.unwrap_or(HOUR)),
        data_usage_limit_mb: request.data_usage_limit_mb,
        authorized_guest_limit: request.authorized_guest_limit,
        authorized_guest_count: Some(0),
        rx_rate_limit_kbps: request.rx_rate_limit_kbps,
        tx_rate_limit_kbps: request.tx_rate_limit_kbps,
        source: DataSource::IntegrationApi,
    }
}

/// `voucher` once `guests` have come in on it, the first of them at
/// `activated_at`.
fn used(mut voucher: Voucher, guests: u32, activated_at: Timestamp, now: Timestamp) -> Voucher {
    let minutes = i64::from(voucher.time_limit_minutes.unwrap_or(HOUR));
    let expires_at = activated_at + SignedDuration::from_mins(minutes);
    voucher.activated_at = Some(activated_at);
    voucher.expires_at = Some(expires_at);
    voucher.expired = expires_at <= now;
    voucher.authorized_guest_count = Some(guests);
    voucher
}

pub(super) fn build(fleet: &mut Fleet, rng: &mut DemoRng) {
    let now = fleet.anchor;
    let ago = |hours: i64| now - SignedDuration::from_hours(hours);
    let request = |name: &str, minutes: u32| CreateVouchersRequest {
        count: 1,
        name: Some(name.into()),
        time_limit_minutes: Some(minutes),
        data_usage_limit_mb: None,
        rx_rate_limit_kbps: None,
        tx_rate_limit_kbps: None,
        authorized_guest_limit: Some(1),
    };
    let guests = fleet
        .clients
        .iter()
        .filter(|client| client.client.guest_auth.is_some())
        .count();
    let guests = u32::try_from(guests).unwrap_or(0);

    // One code on the invitation for everyone at the screening, and the
    // rest of the guests on a slip of their own.
    let visitors = guests.min(4);
    let screening = CreateVouchersRequest {
        authorized_guest_limit: Some(40),
        ..request("Screening night", 12 * HOUR)
    };
    let visitor = request("Studio visitor", 12 * HOUR);
    // Data and speed are capped for people who only need their mail.
    let vendor = CreateVouchersRequest {
        data_usage_limit_mb: Some(2_048),
        rx_rate_limit_kbps: Some(20_000),
        tx_rate_limit_kbps: Some(5_000),
        authorized_guest_limit: Some(3),
        ..request("Catering and vendors", 3 * DAY)
    };
    let open_house = request("Open house", 4 * HOUR);

    let mut vouchers = vec![used(
        unused(rng, &screening, ago(30)),
        guests - visitors,
        ago(6),
        now,
    )];
    for number in 0..7 {
        let voucher = unused(rng, &visitor, ago(26));
        vouchers.push(if number < visitors {
            used(voucher, 1, ago(6), now)
        } else {
            voucher
        });
    }
    vouchers.extend([
        unused(rng, &vendor, ago(3)),
        unused(rng, &vendor, ago(3)),
        used(unused(rng, &open_house, ago(200)), 1, ago(190), now),
        used(unused(rng, &open_house, ago(200)), 1, ago(191), now),
    ]);
    fleet.vouchers = vouchers;
}
