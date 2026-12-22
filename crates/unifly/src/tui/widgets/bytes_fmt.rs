//! Human-readable byte and duration formatting helpers.

/// Format bytes into a compact human-readable string (e.g., "245M", "1.2G").
#[allow(clippy::cast_precision_loss, clippy::as_conversions)]
pub fn fmt_bytes_short(bytes: u64) -> String {
    if bytes >= 1_000_000_000_000 {
        format!("{:.1}T", bytes as f64 / 1_000_000_000_000.0)
    } else if bytes >= 1_000_000_000 {
        format!("{:.1}G", bytes as f64 / 1_000_000_000.0)
    } else if bytes >= 1_000_000 {
        format!("{}M", bytes / 1_000_000)
    } else if bytes >= 1_000 {
        format!("{}K", bytes / 1_000)
    } else {
        format!("{bytes}B")
    }
}

/// Format a TX/RX byte pair as "245M/52M".
pub fn fmt_tx_rx(tx: u64, rx: u64) -> String {
    format!("{}/{}", fmt_bytes_short(tx), fmt_bytes_short(rx))
}

/// Format seconds into a compact human duration (e.g., "47d", "4h 23m", "12m").
pub fn fmt_uptime(secs: u64) -> String {
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let minutes = (secs % 3600) / 60;

    if days > 0 {
        format!("{days}d")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{minutes}m")
    }
}

/// Format a rate in bytes/sec as "245 Mbps".
#[allow(clippy::cast_precision_loss, clippy::as_conversions)]
pub fn fmt_rate(bytes_per_sec: u64) -> String {
    let bits = bytes_per_sec * 8;
    if bits >= 1_000_000_000 {
        format!("{:.1} Gbps", bits as f64 / 1_000_000_000.0)
    } else if bits >= 1_000_000 {
        format!("{:.1} Mbps", bits as f64 / 1_000_000.0)
    } else if bits >= 1_000 {
        format!("{:.1} Kbps", bits as f64 / 1_000.0)
    } else {
        format!("{bits} bps")
    }
}

/// A byte rate as compact bits per second for a table cell: "14M",
/// "543K".
#[allow(clippy::cast_precision_loss, clippy::as_conversions)]
pub fn fmt_bits_short(bytes_per_sec: u64) -> String {
    fmt_rate_axis(bytes_per_sec as f64)
}

/// The speed a link runs at: "1 Gbps", "2.5 Gbps", "100 Mbps".
pub fn fmt_link_speed(mbps: u32) -> String {
    if mbps >= 1000 {
        format!("{} Gbps", f64::from(mbps) / 1000.0)
    } else {
        format!("{mbps} Mbps")
    }
}

/// Compact rate for chart Y-axis labels: "50M", "1.2G", "500K".
/// Input is bytes/sec — converted to bits for display.
pub fn fmt_rate_axis(bytes_per_sec: f64) -> String {
    let bits = bytes_per_sec * 8.0;
    if bits >= 1_000_000_000.0 {
        format!("{:.1}G", bits / 1_000_000_000.0)
    } else if bits >= 1_000_000.0 {
        format!("{:.0}M", bits / 1_000_000.0)
    } else if bits >= 1_000.0 {
        format!("{:.0}K", bits / 1_000.0)
    } else {
        format!("{bits:.0}")
    }
}

/// Render a percentage bar split into filled and empty portions.
///
/// Returns the filled part and the track after it, which together span
/// `width` character positions. The caller applies styling per segment.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::as_conversions
)]
pub fn fmt_pct_bar(pct: f64, width: u16) -> (String, String) {
    let clamped = pct.clamp(0.0, 100.0);
    let filled_count = ((clamped / 100.0) * f64::from(width)).round() as u16;
    let empty_count = width.saturating_sub(filled_count);
    (
        BAR.repeat(usize::from(filled_count)),
        BAR.repeat(usize::from(empty_count)),
    )
}

/// A filled bar cell. Half a row tall, so bars on neighboring rows stay
/// apart instead of fusing into one block.
const BAR: &str = "\u{2584}";

/// The left half of [`BAR`], which ends a bar between two cells.
const BAR_HALF: &str = "\u{2596}";

/// Render a proportional traffic bar, to half-cell precision, padded with
/// spaces to `max_chars`. A value above zero always shows at least a mark.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::as_conversions
)]
pub fn fmt_traffic_bar(value: u64, max_value: u64, max_chars: u16) -> String {
    let width = usize::from(max_chars);
    if max_value == 0 || value == 0 || width == 0 {
        return " ".repeat(width);
    }
    let fraction = (value as f64 / max_value as f64).min(1.0);
    let halves = ((fraction * f64::from(max_chars) * 2.0).round() as usize).max(1);

    let mut bar = BAR.repeat(halves / 2);
    if halves % 2 == 1 {
        bar.push_str(BAR_HALF);
    }
    bar.push_str(&" ".repeat(width.saturating_sub(halves.div_ceil(2))));
    bar
}

#[cfg(test)]
mod tests {
    use super::{fmt_pct_bar, fmt_traffic_bar};

    #[test]
    fn a_traffic_bar_ends_on_a_half_cell_and_fills_its_width() {
        assert_eq!(
            fmt_traffic_bar(100, 100, 4),
            "\u{2584}\u{2584}\u{2584}\u{2584}"
        );
        assert_eq!(fmt_traffic_bar(5, 8, 4), "\u{2584}\u{2584}\u{2596} ");
        assert_eq!(fmt_traffic_bar(0, 100, 4), "    ");
    }

    #[test]
    fn a_tiny_share_still_leaves_a_mark() {
        assert_eq!(fmt_traffic_bar(1, 1_000_000, 4), "\u{2596}   ");
    }

    #[test]
    fn a_percentage_and_its_track_span_the_width() {
        let (filled, track) = fmt_pct_bar(25.0, 8);
        assert_eq!((filled.chars().count(), track.chars().count()), (2, 6));
    }
}
