//! The form for new hotspot vouchers: how many, what for, and what each
//! allows. Everything the controller would refuse is caught here, on the
//! field to fix.

use std::fmt::Display;
use std::ops::RangeInclusive;
use std::str::FromStr;

use unifly_api::CreateVouchersRequest;

use super::super::form::{Draft, ServiceForm};
use super::super::state::format_lease_time;
use super::render::{data_size, speed};

const COUNT: RangeInclusive<u32> = 1..=1_000;
const MINUTES: RangeInclusive<u32> = 1..=1_000_000;
const DATA_MB: RangeInclusive<u64> = 1..=1_048_576;
const SPEED_KBPS: RangeInclusive<u64> = 2..=100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VoucherField {
    Count,
    Note,
    Minutes,
    Guests,
    Data,
    Download,
    Upload,
}

pub(crate) struct VoucherForm {
    draft: Draft<VoucherField>,
}

/// Why a field cannot be sent as it is.
type Invalid = (VoucherField, String);

impl VoucherForm {
    pub(crate) fn new() -> Self {
        Self {
            draft: Draft::new([
                (VoucherField::Count, "1"),
                (VoucherField::Note, ""),
                (VoucherField::Minutes, "1440"),
                (VoucherField::Guests, "1"),
                (VoucherField::Data, ""),
                (VoucherField::Download, ""),
                (VoucherField::Upload, ""),
            ]),
        }
    }

    /// Check the draft and build the request, or keep it open with the
    /// reason.
    pub(super) fn submit(&mut self) -> Option<CreateVouchersRequest> {
        match self.request() {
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

    fn request(&self) -> Result<CreateVouchersRequest, Invalid> {
        let note = self.draft.text(VoucherField::Note);
        Ok(CreateVouchersRequest {
            count: self.number(VoucherField::Count, &COUNT, "Enter a number")?,
            name: (!note.is_empty()).then(|| note.to_owned()),
            time_limit_minutes: Some(self.number(
                VoucherField::Minutes,
                &MINUTES,
                "Enter minutes",
            )?),
            authorized_guest_limit: self.limit(
                VoucherField::Guests,
                &(1..=u32::MAX),
                "Enter how many guests",
            )?,
            data_usage_limit_mb: self.limit(VoucherField::Data, &DATA_MB, "Enter megabytes")?,
            rx_rate_limit_kbps: self.limit(
                VoucherField::Download,
                &SPEED_KBPS,
                "Enter kilobits per second",
            )?,
            tx_rate_limit_kbps: self.limit(
                VoucherField::Upload,
                &SPEED_KBPS,
                "Enter kilobits per second",
            )?,
        })
    }

    fn number<N: FromStr + PartialOrd + Display + Copy>(
        &self,
        field: VoucherField,
        range: &RangeInclusive<N>,
        ask: &str,
    ) -> Result<N, Invalid> {
        self.draft
            .text(field)
            .parse()
            .ok()
            .filter(|number| range.contains(number))
            .ok_or_else(|| {
                (
                    field,
                    format!("{ask}, from {} to {}", range.start(), range.end()),
                )
            })
    }

    /// A limit the voucher may go without. An empty field sets none.
    fn limit<N: FromStr + PartialOrd + Display + Copy>(
        &self,
        field: VoucherField,
        range: &RangeInclusive<N>,
        ask: &str,
    ) -> Result<Option<N>, Invalid> {
        if self.draft.text(field).is_empty() {
            return Ok(None);
        }
        let ask = format!("{ask}, or leave it empty");
        self.number(field, range, &ask).map(Some)
    }
}

impl ServiceForm for VoucherForm {
    type Field = VoucherField;

    fn draft(&self) -> &Draft<VoucherField> {
        &self.draft
    }

    fn draft_mut(&mut self) -> &mut Draft<VoucherField> {
        &mut self.draft
    }

    fn heading(&self) -> &'static str {
        "New vouchers"
    }

    fn fields(&self) -> &'static [VoucherField] {
        use VoucherField::{Count, Data, Download, Guests, Minutes, Note, Upload};
        &[Count, Note, Minutes, Guests, Data, Download, Upload]
    }

    fn label(&self, field: VoucherField) -> &'static str {
        match field {
            VoucherField::Count => "How many",
            VoucherField::Note => "Note",
            VoucherField::Minutes => "Time limit",
            VoucherField::Guests => "Guests per code",
            VoucherField::Data => "Data limit",
            VoucherField::Download => "Download limit",
            VoucherField::Upload => "Upload limit",
        }
    }

    fn placeholder(&self, field: VoucherField) -> &'static str {
        match field {
            VoucherField::Count => "1 to 1000",
            VoucherField::Note => "what they are for",
            VoucherField::Minutes => "minutes",
            VoucherField::Guests => "no limit",
            VoucherField::Data => "no limit, in MB",
            VoucherField::Download | VoucherField::Upload => "no limit, in Kbps",
        }
    }

    fn accepts(field: VoucherField, ch: char) -> bool {
        field == VoucherField::Note || ch.is_ascii_digit()
    }

    /// What a bare number comes to, in the unit it is asked for in.
    fn note(&self, field: VoucherField) -> Option<String> {
        match field {
            VoucherField::Minutes => {
                let minutes = self.number(field, &MINUTES, "").ok()?;
                let long = format_lease_time(u64::from(minutes) * 60);
                Some(format!("minutes = {long} from the first guest"))
            }
            VoucherField::Data => {
                let limit = self.limit(field, &DATA_MB, "").ok()??;
                Some(format!("MB = {}", data_size(limit)))
            }
            VoucherField::Download | VoucherField::Upload => {
                let limit = self.limit(field, &SPEED_KBPS, "").ok()??;
                Some(format!("Kbps = {}", speed(limit)))
            }
            VoucherField::Count | VoucherField::Note | VoucherField::Guests => None,
        }
    }

    fn starts_group(&self, field: VoucherField) -> bool {
        matches!(field, VoucherField::Minutes | VoucherField::Data)
    }
}
